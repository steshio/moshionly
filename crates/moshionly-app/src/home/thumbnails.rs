//! The pictures on Home's cards.
//!
//! A thumbnail is the project's first scene, drawn with the app's own
//! renderer at the middle of the scene's length (things often animate in,
//! so the first moment can be empty). Video is left out: no video is
//! decoded for a thumbnail, with or without `ffmpeg`.
//!
//! The same thread reads the project's own name, which a card shows as the
//! editor does (the file's name until it is read).
//!
//! Thumbnails are made one at a time on a thread of their own, only when a
//! card asks (cards ask while they are on screen), and kept as PNG files in
//! the app's cache folder under a name made from the project's path and the
//! time its file last changed: a project is drawn once, and again only once
//! it has been saved. The pictures of projects no longer listed are
//! removed.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use moshionly_core::{Document, NodeType, build, eval, io};
use moshionly_render::{AssetLoader, FontLibrary, RenderOptions, Renderer};

/// The longer side of a thumbnail, in pixels: sharp on a card at twice the
/// screen's density.
pub const THUMBNAIL_SIZE: f64 = 480.0;

/// The cache folder's subfolder for thumbnails.
const FOLDER: &str = "thumbnails";

/// A card's picture.
#[derive(Clone)]
pub enum Thumb {
    /// Being made; the card shows a quiet placeholder.
    Waiting,
    /// Ready to show.
    Ready(TextureHandle),
    /// There is no picture: the project cannot be read or drawn; why, in
    /// plain words and as a part of a sentence.
    Unreadable(String),
}

/// Something for the thumbnail thread to do.
enum Work {
    /// Find or make the thumbnail of a project file as it was at a time.
    Make {
        path: PathBuf,
        modified: SystemTime,
        cache: Option<PathBuf>,
    },
    /// Remove every cached thumbnail but those named.
    Prune { cache: PathBuf, keep: Vec<String> },
}

/// A thumbnail made, or why it could not be, and the name the project
/// reads in its file, when it could be read.
struct Done {
    path: PathBuf,
    modified: SystemTime,
    picture: Result<ColorImage, String>,
    name: Option<String>,
}

/// The thumbnails of the projects on Home, made off the UI thread.
pub struct Thumbnails {
    fonts: FontLibrary,
    cache: Option<PathBuf>,
    /// The way to the thumbnail thread and back, once it was needed.
    worker: Option<(Sender<Work>, Receiver<Done>)>,
    /// What each project's card shows, for the time its file changed.
    known: HashMap<PathBuf, (SystemTime, Thumb)>,
    /// The name each project reads in its file, as the editor shows it.
    titles: HashMap<PathBuf, String>,
    /// Cached pictures to remove once the thread is there.
    prune: Option<Work>,
}

impl Thumbnails {
    /// Thumbnails drawn with `fonts`, kept nowhere until
    /// [`set_cache`](Self::set_cache) says where.
    pub fn new(fonts: FontLibrary) -> Self {
        Self {
            fonts,
            cache: None,
            worker: None,
            known: HashMap::new(),
            titles: HashMap::new(),
            prune: None,
        }
    }

    /// Keeps thumbnails in `folder` (in a `thumbnails` folder there), or
    /// nowhere.
    pub fn set_cache(&mut self, folder: Option<PathBuf>) {
        self.cache = folder.map(|folder| folder.join(FOLDER));
    }

    /// The picture of the project at `path`, whose file changed at
    /// `modified`. Asking starts making it, off this thread; until it is
    /// there this says [`Thumb::Waiting`].
    pub fn get(&mut self, ctx: &Context, path: &Path, modified: SystemTime) -> Thumb {
        if let Some((time, thumb)) = self.known.get(path)
            && *time == modified
        {
            return thumb.clone();
        }
        self.known
            .insert(path.to_owned(), (modified, Thumb::Waiting));
        let work = Work::Make {
            path: path.to_owned(),
            modified,
            cache: self.cache.clone(),
        };
        let _ = self.sender(ctx).send(work);
        Thumb::Waiting
    }

    /// The name the project at `path` has in its file, as the editor shows
    /// it: the project's own name, or its file's when it has none. `None`
    /// until the thumbnail thread has read it (and for a file it cannot
    /// read): the card shows the file's name then.
    pub fn title(&self, path: &Path) -> Option<&str> {
        self.titles.get(path).map(String::as_str)
    }

    /// Forgets the name read for `path`: it was renamed, and the file's
    /// name is the project's.
    pub fn forget_title(&mut self, path: &Path) {
        self.titles.remove(path);
    }

    /// Takes the thumbnails made since the last frame.
    pub fn poll(&mut self, ctx: &Context) {
        let done: Vec<Done> = match &self.worker {
            Some((_, results)) => results.try_iter().collect(),
            None => return,
        };
        for done in done {
            self.take(ctx, done);
        }
    }

    /// Waits until every thumbnail asked for has arrived, or `limit` has
    /// passed, and says whether they all did. For tests and screenshots;
    /// the window never waits.
    pub fn wait(&mut self, ctx: &Context, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        while self.is_waiting() {
            let Some((_, results)) = &self.worker else {
                return false;
            };
            let left = until.saturating_duration_since(Instant::now());
            match results.recv_timeout(left) {
                Ok(done) => self.take(ctx, done),
                Err(_) => return false,
            }
        }
        true
    }

    /// Whether a thumbnail asked for is still being made.
    pub fn is_waiting(&self) -> bool {
        self.known
            .values()
            .any(|(_, thumb)| matches!(thumb, Thumb::Waiting))
    }

    /// Forgets the thumbnails of projects not in `keep` (path and time),
    /// and removes them from the cache folder, on the thumbnail thread.
    pub fn retain(&mut self, keep: &[(PathBuf, SystemTime)]) {
        self.known.retain(|path, (time, _)| {
            keep.iter()
                .any(|(kept, kept_time)| kept == path && kept_time == time)
        });
        self.titles
            .retain(|path, _| keep.iter().any(|(kept, _)| kept == path));
        let Some(cache) = self.cache.clone() else {
            return;
        };
        let keep = keep
            .iter()
            .map(|(path, time)| file_name(path, *time))
            .collect();
        let prune = Work::Prune { cache, keep };
        match &self.worker {
            Some((work, _)) => {
                let _ = work.send(prune);
            }
            // Done first thing once the thread is started.
            None => self.prune = Some(prune),
        }
    }

    fn take(&mut self, ctx: &Context, done: Done) {
        let Some((time, thumb)) = self.known.get_mut(&done.path) else {
            return;
        };
        if *time != done.modified {
            return;
        }
        match done.name {
            Some(name) => {
                self.titles.insert(done.path.clone(), name);
            }
            None => {
                self.titles.remove(&done.path);
            }
        }
        *thumb = match done.picture {
            Ok(image) => Thumb::Ready(ctx.load_texture(
                format!("thumbnail {}", done.path.display()),
                image,
                TextureOptions::LINEAR,
            )),
            Err(why) => Thumb::Unreadable(why),
        };
    }

    /// The way to the thumbnail thread, started the first time.
    fn sender(&mut self, ctx: &Context) -> &Sender<Work> {
        let fonts = &self.fonts;
        let prune = &mut self.prune;
        &self
            .worker
            .get_or_insert_with(|| {
                let (work, jobs) = channel();
                if let Some(prune) = prune.take() {
                    let _ = work.send(prune);
                }
                let (done, results) = channel();
                let fonts = fonts.clone();
                let ctx = ctx.clone();
                // The thread ends when this side lets go of its channel.
                let _ = std::thread::Builder::new()
                    .name("thumbnails".to_owned())
                    .spawn(move || run(&jobs, &done, &fonts, &ctx));
                (work, results)
            })
            .0
    }
}

/// The thumbnail thread: one picture at a time, as asked.
fn run(jobs: &Receiver<Work>, done: &Sender<Done>, fonts: &FontLibrary, ctx: &Context) {
    for work in jobs {
        match work {
            Work::Make {
                path,
                modified,
                cache,
            } => {
                let (picture, name) = make(cache.as_deref(), &path, modified, fonts);
                if done
                    .send(Done {
                        path,
                        modified,
                        picture,
                        name,
                    })
                    .is_err()
                {
                    return;
                }
                ctx.request_repaint();
            }
            Work::Prune { cache, keep } => prune(&cache, &keep),
        }
    }
}

/// The name of the cached thumbnail of `path` as it was at `modified`.
fn file_name(path: &Path, modified: SystemTime) -> String {
    let mut hasher = std::hash::DefaultHasher::new();
    path.hash(&mut hasher);
    modified.hash(&mut hasher);
    format!("{:016x}.png", hasher.finish())
}

/// The thumbnail from the cache, or made and put there, and the name the
/// project has in its file. The file is read once for both.
fn make(
    cache: Option<&Path>,
    path: &Path,
    modified: SystemTime,
    fonts: &FontLibrary,
) -> (Result<ColorImage, String>, Option<String>) {
    let document = io::load(path);
    let name = document
        .as_ref()
        .ok()
        .map(|document| super::display_name(&document.name, path));
    let file = cache.map(|cache| cache.join(file_name(path, modified)));
    if let Some(file) = &file
        && let Ok(image) = image::open(file)
    {
        let image = image.to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        return (
            Ok(ColorImage::from_rgba_unmultiplied(size, image.as_raw())),
            name,
        );
    }
    let picture = match document {
        Ok(document) => render_document(document, path, fonts),
        Err(error) => Err(unreadable(&error)),
    };
    if let (Ok(picture), Some(file)) = (&picture, &file) {
        // A cache that cannot be written only means drawing it again.
        let _ = write_png(file, picture);
    }
    (picture, name)
}

/// Writes `picture` to `file` whole or not at all.
fn write_png(file: &Path, picture: &ColorImage) -> image::ImageResult<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let partial = file.with_extension("part");
    let rgba: Vec<u8> = picture
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_srgba_unmultiplied())
        .collect();
    image::save_buffer_with_format(
        &partial,
        &rgba,
        picture.width() as u32,
        picture.height() as u32,
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )?;
    std::fs::rename(&partial, file)?;
    Ok(())
}

/// Removes the thumbnails in `cache` not named in `keep`.
fn prune(cache: &Path, keep: &[String]) {
    let Ok(entries) = std::fs::read_dir(cache) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".png") && !keep.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Draws the first scene of the project at `path` at the middle of its
/// length, [`THUMBNAIL_SIZE`] pixels along its longer side, without its
/// videos. Says why not, in plain words, when the project cannot be read.
#[cfg(test)]
pub fn render_thumbnail(path: &Path, fonts: &FontLibrary) -> Result<ColorImage, String> {
    let document = io::load(path).map_err(|error| unreadable(&error))?;
    render_document(document, path, fonts)
}

/// [`render_thumbnail`] for `document`, read from the file at `path`
/// (which its pictures are found next to).
fn render_document(
    mut document: Document,
    path: &Path,
    fonts: &FontLibrary,
) -> Result<ColorImage, String> {
    let videos: Vec<_> = document
        .nodes()
        .filter(|node| node.node_type() == NodeType::Video)
        .map(|node| node.id.clone())
        .collect();
    if !videos.is_empty() {
        document
            .apply(&build::remove(&document, &videos))
            .map_err(|_| "it can’t be drawn".to_owned())?;
    }
    let artboard = document
        .artboards()
        .first()
        .cloned()
        .ok_or_else(|| "it has no scenes yet".to_owned())?;
    let middle = eval::duration_of(&document, &artboard).unwrap_or(0.0) / 2.0;
    let scene = eval::evaluate(&document, &artboard, middle, fonts)
        .map_err(|_| "it can’t be drawn".to_owned())?;
    let longest = scene.width.max(scene.height);
    if !(longest.is_finite() && longest > 0.0) {
        return Err("its first scene has no size".to_owned());
    }
    let renderer = Renderer::new(fonts.clone(), AssetLoader::new(Some(path.to_owned())));
    let frame = renderer
        .render(
            &scene,
            &RenderOptions::new().with_scale(THUMBNAIL_SIZE / longest),
        )
        .map_err(|_| "it can’t be drawn".to_owned())?;
    let size = [frame.width() as usize, frame.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(
        size,
        &frame.to_unpremultiplied(),
    ))
}

/// Why a project file cannot be read, in plain words and as a part of a
/// sentence: no file names, no format jargon.
fn unreadable(error: &io::LoadError) -> String {
    use io::LoadError::{
        BadField, BadNode, Invalid, Io, Migration, NewerVersion, NotJson, WrongFormat,
    };
    match error {
        Io { .. } => "the file can’t be read",
        NotJson(_) | WrongFormat { .. } => "it is not a Moshionly project",
        NewerVersion { .. } => "it was saved by a newer Moshionly",
        BadField { .. } | BadNode { .. } | Migration { .. } | Invalid(_) => {
            "the project file is damaged"
        }
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEMO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../moshionly-core/examples/demo.moshi"
    );

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "moshionly-app-thumbs-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn time_of(path: &Path) -> SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    /// Sets a file's time, so tests need no waiting for the clock.
    fn set_time(path: &Path, time: SystemTime) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(time).unwrap();
    }

    #[test]
    fn a_thumbnail_shows_the_middle_of_the_first_scene() {
        let picture = render_thumbnail(Path::new(DEMO), &FontLibrary::bundled()).unwrap();
        assert_eq!(picture.width().max(picture.height()), 480);
        let first = picture.pixels[0];
        assert!(picture.pixels.iter().any(|pixel| *pixel != first));
        let why = render_thumbnail(Path::new("/nowhere/gone.moshi"), &FontLibrary::bundled())
            .unwrap_err();
        assert_eq!(why, "the file can’t be read");
    }

    #[test]
    fn a_projects_own_name_is_read_with_its_picture() {
        let root = scratch("title");
        let named = root.join("Untitled.moshi");
        let mut document = moshionly_core::Document::new("  Brand motion ");
        document.name = "  Brand motion ".to_owned();
        io::save(&document, &named).unwrap();
        let unnamed = root.join("Draft.moshi");
        io::save(&moshionly_core::Document::new(""), &unnamed).unwrap();
        let broken = root.join("broken.moshi");
        std::fs::write(&broken, "not a project").unwrap();
        let ctx = Context::default();
        let mut thumbnails = Thumbnails::new(FontLibrary::bundled());
        thumbnails.set_cache(Some(root.join("cache")));
        for file in [&named, &unnamed, &broken] {
            thumbnails.get(&ctx, file, time_of(file));
        }
        // Not read yet: the card shows the file's name.
        assert_eq!(thumbnails.title(&named), None);
        assert!(thumbnails.wait(&ctx, Duration::from_secs(60)));
        assert_eq!(thumbnails.title(&named), Some("Brand motion"));
        assert_eq!(
            thumbnails.title(&unnamed),
            Some("Draft"),
            "no name of its own"
        );
        assert_eq!(thumbnails.title(&broken), None);

        // Read again, with the picture now from the cache.
        let mut again = Thumbnails::new(FontLibrary::bundled());
        again.set_cache(Some(root.join("cache")));
        again.get(&ctx, &named, time_of(&named));
        assert!(again.wait(&ctx, Duration::from_secs(60)));
        assert_eq!(again.title(&named), Some("Brand motion"));

        // Renamed, or gone from the list: forgotten.
        again.forget_title(&named);
        assert_eq!(again.title(&named), None);
        thumbnails.retain(&[(unnamed.clone(), time_of(&unnamed))]);
        assert_eq!(thumbnails.title(&named), None);
        assert_eq!(thumbnails.title(&unnamed), Some("Draft"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_video_is_left_out_without_ffmpeg() {
        let root = scratch("video");
        let file = root.join("clip.moshi");
        std::fs::write(
            &file,
            r##"{"format":"moshionly","version":3,"name":"Clip","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":200,"height":100,
             "duration":2000,"fill":"#FF0000"},
            {"id":"film","parent":"ab","index":"a0","type":"video","source":"film.mp4",
             "width":200,"height":100,"start":0,"end":2000}
            ]}"##,
        )
        .unwrap();
        let picture = render_thumbnail(&file, &FontLibrary::bundled()).unwrap();
        // Red all over: no placeholder where the video would be.
        let red = egui::Color32::from_rgb(255, 0, 0);
        assert!(picture.pixels.iter().all(|pixel| *pixel == red));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn thumbnails_are_made_off_this_thread_and_kept_by_path_and_time() {
        let root = scratch("cache");
        let file = root.join("demo.moshi");
        std::fs::copy(DEMO, &file).unwrap();
        let broken = root.join("broken.moshi");
        std::fs::write(&broken, "not a project").unwrap();
        let ctx = Context::default();
        let mut thumbnails = Thumbnails::new(FontLibrary::bundled());
        thumbnails.set_cache(Some(root.join("cache")));
        let modified = time_of(&file);

        // Asking answers at once; the picture comes later.
        assert!(matches!(
            thumbnails.get(&ctx, &file, modified),
            Thumb::Waiting
        ));
        assert!(matches!(
            thumbnails.get(&ctx, &broken, time_of(&broken)),
            Thumb::Waiting
        ));
        assert!(thumbnails.wait(&ctx, Duration::from_secs(60)));
        assert!(matches!(
            thumbnails.get(&ctx, &file, modified),
            Thumb::Ready(_)
        ));
        match thumbnails.get(&ctx, &broken, time_of(&broken)) {
            Thumb::Unreadable(why) => assert_eq!(why, "it is not a Moshionly project"),
            _ => panic!("the broken file has a picture"),
        }
        let cached = root
            .join("cache/thumbnails")
            .join(file_name(&file, modified));
        assert!(cached.exists());

        // The same file at the same time comes from the cache: here the
        // file is no project any more, but its time says it is unchanged.
        std::fs::write(&file, "not a project now").unwrap();
        set_time(&file, modified);
        let mut again = Thumbnails::new(FontLibrary::bundled());
        again.set_cache(Some(root.join("cache")));
        again.get(&ctx, &file, modified);
        assert!(again.wait(&ctx, Duration::from_secs(60)));
        assert!(matches!(again.get(&ctx, &file, modified), Thumb::Ready(_)));

        // Saved since: drawn again, from the file as it is now.
        let saved = modified + Duration::from_secs(60);
        set_time(&file, saved);
        again.get(&ctx, &file, saved);
        assert!(again.wait(&ctx, Duration::from_secs(60)));
        assert!(matches!(
            again.get(&ctx, &file, saved),
            Thumb::Unreadable(_)
        ));

        // A project gone from Home takes its pictures with it. The thread
        // works in order, so once a later picture is back the old one is
        // gone.
        again.retain(&[]);
        again.get(&ctx, &broken, time_of(&broken));
        assert!(again.wait(&ctx, Duration::from_secs(60)));
        assert!(!cached.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
