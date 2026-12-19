//! Native file dialogs.
//!
//! Thin helpers over the operating system's open and save panels, so the rest
//! of the app never spells out file filters. Each one blocks until the user
//! answers and returns `None` when they cancel.
//!
//! The editor asks through the [`Dialogs`] trait, so that tests can answer
//! in the user's place: [`NativeDialogs`] shows the real panels and
//! [`NoDialogs`] cancels every question.

use std::path::{Path, PathBuf};

use moshionly_export::Format;

/// File extension of Moshionly projects, without the dot.
pub const PROJECT_EXTENSION: &str = "moshi";

/// Image formats that can be placed on the canvas.
pub const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// Vector files that are drawn as layers, not placed as pictures: an SVG, and
/// an SVG that is compressed. They are kept out of [`IMAGE_EXTENSIONS`] on
/// purpose, because images are copied into the project and these are not.
pub const SVG_EXTENSIONS: [&str; 2] = ["svg", "svgz"];

/// Video formats offered for import. Anything `ffmpeg` reads works; these
/// are the common ones.
pub const VIDEO_EXTENSIONS: [&str; 5] = ["mp4", "mov", "m4v", "webm", "mkv"];

/// Sound formats offered for import.
pub const SOUND_EXTENSIONS: [&str; 8] = ["mp3", "wav", "m4a", "aac", "flac", "ogg", "aif", "aiff"];

/// What a file dialog answered. Cancelling stays quiet. [`Unavailable`]
/// means the system could not show a dialog at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogAnswer<T> {
    /// The person chose this.
    Chosen(T),
    /// The person dismissed the dialog.
    Cancelled,
    /// No file chooser could be opened.
    Unavailable,
}

/// The questions the editor asks with a file dialog.
pub trait Dialogs {
    /// Which project to open.
    fn open_project(&self) -> Option<PathBuf>;
    /// Where to save a project named `suggested_name`.
    fn save_project(&self, suggested_name: &str) -> Option<PathBuf>;
    /// Which images to import.
    fn import_images(&self) -> Option<Vec<PathBuf>>;
    /// Which images and SVG files to import. Dialogs that do not know about
    /// SVG ask for images alone.
    fn import_images_or_svg(&self) -> Option<Vec<PathBuf>> {
        self.import_images()
    }
    /// Which video and sound files to import. Nothing is asked unless a
    /// dialog says otherwise.
    fn import_media(&self) -> Option<Vec<PathBuf>> {
        None
    }
    /// Where to write an export in `format`, named after `suggested_name`.
    /// For a PNG sequence this is a new folder. Nothing is asked unless a
    /// dialog says otherwise.
    fn export_to(&self, suggested_name: &str, format: Format) -> Option<PathBuf> {
        let _ = (suggested_name, format);
        None
    }

    /// [`open_project`](Self::open_project), telling a cancel apart from a
    /// dialog that could not open. The default treats `None` as a cancel,
    /// which is what tests want.
    fn open_project_answer(&self) -> DialogAnswer<PathBuf> {
        match self.open_project() {
            Some(path) => DialogAnswer::Chosen(path),
            None => DialogAnswer::Cancelled,
        }
    }

    /// [`save_project`](Self::save_project), with the same distinction.
    fn save_project_answer(&self, suggested_name: &str) -> DialogAnswer<PathBuf> {
        match self.save_project(suggested_name) {
            Some(path) => DialogAnswer::Chosen(path),
            None => DialogAnswer::Cancelled,
        }
    }

    /// [`import_images`](Self::import_images), with the same distinction.
    fn import_images_answer(&self) -> DialogAnswer<Vec<PathBuf>> {
        match self.import_images() {
            Some(paths) => DialogAnswer::Chosen(paths),
            None => DialogAnswer::Cancelled,
        }
    }

    /// [`import_images_or_svg`](Self::import_images_or_svg), with the same
    /// distinction.
    fn import_images_or_svg_answer(&self) -> DialogAnswer<Vec<PathBuf>> {
        match self.import_images_or_svg() {
            Some(paths) => DialogAnswer::Chosen(paths),
            None => DialogAnswer::Cancelled,
        }
    }

    /// [`import_media`](Self::import_media), with the same distinction.
    fn import_media_answer(&self) -> DialogAnswer<Vec<PathBuf>> {
        match self.import_media() {
            Some(paths) => DialogAnswer::Chosen(paths),
            None => DialogAnswer::Cancelled,
        }
    }

    /// [`export_to`](Self::export_to), with the same distinction.
    fn export_to_answer(&self, suggested_name: &str, format: Format) -> DialogAnswer<PathBuf> {
        match self.export_to(suggested_name, format) {
            Some(path) => DialogAnswer::Chosen(path),
            None => DialogAnswer::Cancelled,
        }
    }
}

/// The operating system's own dialogs.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeDialogs;

impl Dialogs for NativeDialogs {
    fn open_project(&self) -> Option<PathBuf> {
        open_project()
    }

    fn save_project(&self, suggested_name: &str) -> Option<PathBuf> {
        save_project(suggested_name)
    }

    fn import_images(&self) -> Option<Vec<PathBuf>> {
        import_images()
    }

    fn import_images_or_svg(&self) -> Option<Vec<PathBuf>> {
        import_images_or_svg()
    }

    fn import_media(&self) -> Option<Vec<PathBuf>> {
        import_media()
    }

    fn export_to(&self, suggested_name: &str, format: Format) -> Option<PathBuf> {
        export_to(suggested_name, format)
    }

    fn open_project_answer(&self) -> DialogAnswer<PathBuf> {
        ask(open_project)
    }

    fn save_project_answer(&self, suggested_name: &str) -> DialogAnswer<PathBuf> {
        let name = suggested_name.to_owned();
        ask(move || save_project(&name))
    }

    fn import_images_answer(&self) -> DialogAnswer<Vec<PathBuf>> {
        ask(import_images)
    }

    fn import_images_or_svg_answer(&self) -> DialogAnswer<Vec<PathBuf>> {
        ask(import_images_or_svg)
    }

    fn import_media_answer(&self) -> DialogAnswer<Vec<PathBuf>> {
        ask(import_media)
    }

    fn export_to_answer(&self, suggested_name: &str, format: Format) -> DialogAnswer<PathBuf> {
        let name = suggested_name.to_owned();
        ask(move || export_to(&name, format))
    }
}

/// Runs a dialog when a file chooser can be shown. Without one, the call
/// is not made: it would fail the same way a cancel does, and the person
/// would see nothing.
fn ask<T>(run: impl FnOnce() -> Option<T>) -> DialogAnswer<T> {
    if !chooser_available() {
        return DialogAnswer::Unavailable;
    }
    match run() {
        Some(value) => DialogAnswer::Chosen(value),
        None => DialogAnswer::Cancelled,
    }
}

/// Whether the operating system can show a file dialog.
///
/// On Linux, `rfd` uses the desktop portal. If that service is not there
/// the dialog returns nothing, which looks exactly like a cancel. The
/// answer is worked out once and kept for the session.
fn chooser_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *AVAILABLE.get_or_init(|| reachable_on_bus("org.freedesktop.portal.Desktop", ask_bus))
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// Whether `name` can answer on the session bus: D-Bus can start it when it
/// is first used (most desktops start the portal that way), or it is
/// running already. Usually one quick call. `ask` calls a method of the
/// bus, as [`ask_bus`] does. A missing `dbus-send` counts as available, so
/// a machine we cannot ask does not grow a fake error.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn reachable_on_bus(name: &str, ask: impl Fn(&str, Option<&str>) -> Option<String>) -> bool {
    match ask("ListActivatableNames", None) {
        None => true,
        Some(reply) if lists_name(&reply, name) => true,
        Some(_) => ask("NameHasOwner", Some(name)).is_none_or(|reply| says_true(&reply)),
    }
}

/// Calls `method` of the session bus itself with `dbus-send`, passing
/// `name` when it is given, and returns what it printed. `None` when
/// `dbus-send` could not be run.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn ask_bus(method: &str, name: Option<&str>) -> Option<String> {
    let mut command = std::process::Command::new("dbus-send");
    command.args([
        "--session",
        "--dest=org.freedesktop.DBus",
        "--type=method_call",
        "--print-reply",
        "--reply-timeout=2000",
        "/org/freedesktop/DBus",
        &format!("org.freedesktop.DBus.{method}"),
    ]);
    if let Some(name) = name {
        command.arg(format!("string:{name}"));
    }
    let output = command.output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Whether a reply printed by `dbus-send --print-reply` has `name` among
/// its strings, as `ListActivatableNames` lists them.
fn lists_name(reply: &str, name: &str) -> bool {
    let wanted = format!("string \"{name}\"");
    reply.lines().any(|line| line.trim() == wanted)
}

/// Whether a reply printed by `dbus-send --print-reply` is `true`.
fn says_true(reply: &str) -> bool {
    reply.lines().any(|line| line.trim() == "boolean true")
}

/// Dialogs that are cancelled straight away: for tests and for running
/// without a window.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoDialogs;

impl Dialogs for NoDialogs {
    fn open_project(&self) -> Option<PathBuf> {
        None
    }

    fn save_project(&self, _suggested_name: &str) -> Option<PathBuf> {
        None
    }

    fn import_images(&self) -> Option<Vec<PathBuf>> {
        None
    }
}

/// Whether `path` names an image the editor can place.
pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        IMAGE_EXTENSIONS
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// Whether `path` names an SVG file, which is drawn as layers.
pub fn is_svg(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        SVG_EXTENSIONS
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// Whether `path` names a video or sound file the editor offers to import.
pub fn is_media(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        VIDEO_EXTENSIONS
            .iter()
            .chain(&SOUND_EXTENSIONS)
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// Whether `path` names a Moshionly project.
pub fn is_project(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(PROJECT_EXTENSION))
}

/// Asks which project to open.
pub fn open_project() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Open project")
        .add_filter("Moshionly project", &[PROJECT_EXTENSION])
        .pick_file()
}

/// Asks where to save a project. `suggested_name` is the project's name,
/// with or without the extension.
pub fn save_project(suggested_name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Save project")
        .add_filter("Moshionly project", &[PROJECT_EXTENSION])
        .set_file_name(file_name(suggested_name, PROJECT_EXTENSION))
        .save_file()
}

/// Asks which images to import.
pub fn import_images() -> Option<Vec<PathBuf>> {
    rfd::FileDialog::new()
        .set_title("Import image")
        .add_filter("Images", &IMAGE_EXTENSIONS)
        .pick_files()
}

/// Asks which images and SVG files to import.
pub fn import_images_or_svg() -> Option<Vec<PathBuf>> {
    let all: Vec<&str> = IMAGE_EXTENSIONS
        .iter()
        .chain(&SVG_EXTENSIONS)
        .copied()
        .collect();
    rfd::FileDialog::new()
        .set_title("Import image or SVG")
        .add_filter("Images and SVG", &all)
        .add_filter("Images", &IMAGE_EXTENSIONS)
        .add_filter("SVG", &SVG_EXTENSIONS)
        .pick_files()
}

/// Asks which video and sound files to import.
pub fn import_media() -> Option<Vec<PathBuf>> {
    let all: Vec<&str> = VIDEO_EXTENSIONS
        .iter()
        .chain(&SOUND_EXTENSIONS)
        .copied()
        .collect();
    rfd::FileDialog::new()
        .set_title("Import video or sound")
        .add_filter("Video and sound", &all)
        .add_filter("Video", &VIDEO_EXTENSIONS)
        .add_filter("Sound", &SOUND_EXTENSIONS)
        .pick_files()
}

/// Asks where to write an export in `format`. `suggested_name` is usually the
/// project's or the artboard's name. A PNG sequence is written as a new
/// folder of that name.
pub fn export_to(suggested_name: &str, format: Format) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new().set_title(format!("Export {}", format.label()));
    match format.extension() {
        Some(extension) => dialog
            .add_filter(format.label(), &[extension])
            .set_file_name(file_name(suggested_name, extension))
            .save_file(),
        None => dialog
            .set_file_name(folder_name(suggested_name))
            .save_file(),
    }
}

/// A folder name made from a display name, as [`file_name`] without the
/// extension.
pub fn folder_name(name: &str) -> String {
    let named = file_name(name, "x");
    named.strip_suffix(".x").unwrap_or(&named).to_owned()
}

/// A file name made from a display name: characters a file system rejects
/// are replaced, and the extension is added unless it is already there.
pub fn file_name(name: &str, extension: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let stem = cleaned.trim_matches(|c| c == '.' || c == ' ');
    let stem = if stem.is_empty() { "Untitled" } else { stem };
    let already = Path::new(stem)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension));
    if already {
        stem.to_owned()
    } else {
        format!("{stem}.{extension}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_get_their_extension_once() {
        assert_eq!(
            file_name("Launch teaser", PROJECT_EXTENSION),
            "Launch teaser.moshi"
        );
        assert_eq!(file_name("teaser.moshi", PROJECT_EXTENSION), "teaser.moshi");
        assert_eq!(file_name("teaser.MP4", "mp4"), "teaser.MP4");
        assert_eq!(file_name("v1.2 final", "gif"), "v1.2 final.gif");
    }

    #[test]
    fn file_names_are_safe_for_the_file_system() {
        assert_eq!(file_name("a/b:c", "png"), "a-b-c.png");
        assert_eq!(file_name("  ", "png"), "Untitled.png");
        assert_eq!(file_name("...", "png"), "Untitled.png");
        assert_eq!(file_name("tab\there", "png"), "tab-here.png");
    }

    #[test]
    fn files_are_told_apart_by_their_extension() {
        assert!(is_image(Path::new("a/b/Photo.JPG")));
        assert!(is_image(Path::new("dot.webp")));
        assert!(!is_image(Path::new("notes.txt")));
        assert!(is_svg(Path::new("a/Logo.SVG")));
        assert!(is_svg(Path::new("icon.svgz")));
        assert!(!is_svg(Path::new("svg")));
        assert!(!is_image(Path::new("logo.svg")), "an SVG is not a picture");
        assert!(is_media(Path::new("Beach.MOV")));
        assert!(is_media(Path::new("a/song.mp3")));
        assert!(is_media(Path::new("voice.aiff")));
        assert!(!is_media(Path::new("dot.png")));
        assert!(!is_media(Path::new("mp4")));
        assert_eq!(NoDialogs.import_media(), None);
        assert!(is_project(Path::new("teaser.moshi")));
        assert!(!is_project(Path::new("teaser.moshi.bak")));
        assert!(!is_project(Path::new("moshi")));
        assert_eq!(NoDialogs.open_project(), None);
    }

    #[test]
    fn bus_replies_are_read_line_by_line() {
        let listed = "method return time=1.2 sender=org.freedesktop.DBus -> destination=:1.9 \
                      serial=3 reply_serial=2
   array [
      string \"org.freedesktop.DBus\"
      string \"org.freedesktop.portal.Desktop\"
      string \"org.freedesktop.portal.Documents\"
   ]
";
        assert!(lists_name(listed, "org.freedesktop.portal.Desktop"));
        assert!(lists_name(listed, "org.freedesktop.DBus"));
        // Only whole names count.
        assert!(!lists_name(listed, "org.freedesktop.portal"));
        assert!(!lists_name("", "org.freedesktop.portal.Desktop"));
        assert!(says_true("method return time=1.2\n   boolean true\n"));
        assert!(!says_true("method return time=1.2\n   boolean false\n"));
        assert!(!says_true(""));
    }

    #[test]
    fn a_portal_that_starts_on_demand_counts_as_there() {
        const PORTAL: &str = "org.freedesktop.portal.Desktop";
        let calls = std::cell::RefCell::new(Vec::new());
        // A bus that answers with `activatable` and `running`, noting each
        // call.
        let bus = |activatable: &'static str, running: &'static str| {
            let calls = &calls;
            move |method: &str, _: Option<&str>| {
                calls.borrow_mut().push(method.to_owned());
                Some(match method {
                    "ListActivatableNames" => activatable.to_owned(),
                    _ => running.to_owned(),
                })
            }
        };
        let listed = "   array [\n      string \"org.freedesktop.portal.Desktop\"\n   ]\n";
        let empty = "   array [\n   ]\n";
        // Started on demand: one call is enough.
        assert!(reachable_on_bus(PORTAL, bus(listed, "   boolean false\n")));
        assert_eq!(calls.take(), ["ListActivatableNames"]);
        // Not started on demand, but running.
        assert!(reachable_on_bus(PORTAL, bus(empty, "   boolean true\n")));
        assert_eq!(calls.take(), ["ListActivatableNames", "NameHasOwner"]);
        // Neither: there is no file chooser.
        assert!(!reachable_on_bus(PORTAL, bus(empty, "   boolean false\n")));
        // No session bus to ask: `dbus-send` prints nothing.
        assert!(!reachable_on_bus(PORTAL, bus("", "")));
        // No `dbus-send` at all: assume the chooser works.
        assert!(reachable_on_bus(PORTAL, |_: &str, _: Option<&str>| None));
    }

    #[test]
    fn exports_are_named_after_the_scene() {
        assert_eq!(folder_name("Scene 1"), "Scene 1");
        assert_eq!(folder_name("a/b"), "a-b");
        assert_eq!(folder_name(" "), "Untitled");
        assert_eq!(NoDialogs.export_to("Scene", Format::Gif), None);
    }
}
