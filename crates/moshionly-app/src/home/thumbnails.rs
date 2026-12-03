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
//!
//! A queued picture whose card is no longer on screen when its turn comes is
//! skipped, and only [`MOST_TEXTURES`] pictures are kept in the window's
//! memory: the ones shown least recently are let go (and come back quickly
//! from the cache folder).

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use moshionly_core::{Document, NodeType, build, eval, io};
use moshionly_render::{AssetLoader, FontLibrary, RenderOptions, Renderer};

/// The longer side of a thumbnail, in pixels: sharp on a card at twice the
/// screen's density.
pub const THUMBNAIL_SIZE: f64 = 480.0;

/// The cache folder's subfolder for thumbnails.
const FOLDER: &str = "thumbnails";

/// The most pictures kept as textures at once. A card on screen always
/// keeps its picture, so this is a floor on what a very big window shows.
pub const MOST_TEXTURES: usize = 64;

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
    Prune {
        cache: PathBuf,
        keep: HashSet<String>,
    },
}

/// What the thumbnail thread did with a job.
enum Outcome {
    /// A thumbnail made, or why it could not be, and the name the project
    /// reads in its file, when it could be read.
    Made {
        picture: Result<ColorImage, String>,
        name: Option<String>,
    },
    /// Its card was no longer on screen when its turn came.
    Skipped,
}

/// What the thumbnail thread says it did for a project's file as it was at
/// a time.
struct Done {
    path: PathBuf,
    modified: SystemTime,
    outcome: Outcome,
}

/// The projects whose cards are on screen: the thumbnail thread makes
/// nothing for others.
type Wanted = Arc<Mutex<HashSet<PathBuf>>>;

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
    /// The frame in which each project's card last asked for its picture,
    /// counting frames by [`poll`](Self::poll).
    shown: HashMap<PathBuf, u64>,
    /// The frame now.
    frame: u64,
    /// The cards that asked in this frame so far.
    asked: HashSet<PathBuf>,
    /// The cards that asked in this frame or the one before.
    wanted: Wanted,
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
            shown: HashMap::new(),
            frame: 0,
            asked: HashSet::new(),
            wanted: Arc::default(),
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
    /// there this says [`Thumb::Waiting`]. A card asks in every frame it is
    /// on screen: a picture nobody asked for lately is not made.
    pub fn get(&mut self, ctx: &Context, path: &Path, modified: SystemTime) -> Thumb {
        self.note_asked(path);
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

    /// Notes that the card of `path` is on screen in this frame.
    fn note_asked(&mut self, path: &Path) {
        match self.shown.get_mut(path) {
            Some(frame) => *frame = self.frame,
            None => {
                self.shown.insert(path.to_owned(), self.frame);
            }
        }
        if !self.asked.contains(path) {
            self.asked.insert(path.to_owned());
        }
        if let Ok(mut wanted) = self.wanted.lock()
            && !wanted.contains(path)
        {
            wanted.insert(path.to_owned());
        }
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

    /// Starts a frame: takes the thumbnails made since the last one, and
    /// lets go of the pictures of cards that have been off screen longest
    /// when there are more than [`MOST_TEXTURES`].
    pub fn poll(&mut self, ctx: &Context) {
        // Only what asked in the frame before stays wanted.
        let before = std::mem::take(&mut self.asked);
        if let Ok(mut wanted) = self.wanted.lock() {
            wanted.retain(|path| before.contains(path));
        }
        self.frame += 1;
        let done: Vec<Done> = match &self.worker {
            Some((_, results)) => results.try_iter().collect(),
            None => Vec::new(),
        };
        for done in done {
            self.take(ctx, done);
        }
        self.let_go_of_old_pictures();
    }

    /// How many pictures are kept as textures now.
    pub fn textures(&self) -> usize {
        self.known
            .values()
            .filter(|(_, thumb)| matches!(thumb, Thumb::Ready(_)))
            .count()
    }

    /// Lets go of pictures, those shown least recently first, until at most
    /// [`MOST_TEXTURES`] are kept. A card that asked in the last frame
    /// keeps its picture.
    fn let_go_of_old_pictures(&mut self) {
        let over = self.textures().saturating_sub(MOST_TEXTURES);
        if over == 0 {
            return;
        }
        let recent = self.frame.saturating_sub(1);
        let mut old: Vec<(u64, PathBuf)> = self
            .known
            .iter()
            .filter(|(_, (_, thumb))| matches!(thumb, Thumb::Ready(_)))
            .map(|(path, _)| (self.shown.get(path).copied().unwrap_or(0), path.clone()))
            .filter(|(shown, _)| *shown < recent)
            .collect();
        old.sort();
        for (_, path) in old.into_iter().take(over) {
            self.known.remove(&path);
            self.shown.remove(&path);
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
        let kept: HashMap<&Path, SystemTime> = keep
            .iter()
            .map(|(path, time)| (path.as_path(), *time))
            .collect();
        self.known
            .retain(|path, (time, _)| kept.get(path.as_path()) == Some(time));
        self.titles
            .retain(|path, _| kept.contains_key(path.as_path()));
        self.shown
            .retain(|path, _| kept.contains_key(path.as_path()));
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
        let (picture, name) = match done.outcome {
            Outcome::Made { picture, name } => (picture, name),
            // Nobody wanted it any more: forgotten, so that the next card
            // that asks for it starts it again.
            Outcome::Skipped => {
                self.known.remove(&done.path);
                return;
            }
        };
        match name {
            Some(name) => {
                self.titles.insert(done.path.clone(), name);
            }
            None => {
                self.titles.remove(&done.path);
            }
        }
        *thumb = match picture {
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
        let wanted = &self.wanted;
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
                let wanted = Arc::clone(wanted);
                // The thread ends when this side lets go of its channel.
                let _ = std::thread::Builder::new()
                    .name("thumbnails".to_owned())
                    .spawn(move || run(&jobs, &done, &fonts, &ctx, &wanted));
                (work, results)
            })
            .0
    }
}

/// The thumbnail thread: one picture at a time, as asked, for the cards
/// still on screen when their turn comes.
fn run(
    jobs: &Receiver<Work>,
    done: &Sender<Done>,
    fonts: &FontLibrary,
    ctx: &Context,
    wanted: &Wanted,
) {
    for work in jobs {
        match work {
            Work::Make {
                path,
                modified,
                cache,
            } => {
                let still_wanted = wanted.lock().map_or(true, |wanted| wanted.contains(&path));
                let outcome = if still_wanted {
                    let (picture, name) = make(cache.as_deref(), &path, modified, fonts);
                    Outcome::Made { picture, name }
                } else {
                    Outcome::Skipped
                };
                if done
                    .send(Done {
                        path,
                        modified,
                        outcome,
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
fn prune(cache: &Path, keep: &HashSet<String>) {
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

    /// `count` copies of the demo project in `root`, named `p0`, `p1`...
    fn demo_copies(root: &Path, count: usize) -> Vec<PathBuf> {
        (0..count)
            .map(|n| {
                let file = root.join(format!("p{n}.moshi"));
                std::fs::copy(DEMO, &file).unwrap();
                file
            })
            .collect()
    }

    #[test]
    fn only_the_pictures_shown_lately_are_kept_as_textures() {
        let root = scratch("textures");
        let files = demo_copies(&root, MOST_TEXTURES + 6);
        let ctx = Context::default();
        let mut thumbnails = Thumbnails::new(FontLibrary::bundled());
        thumbnails.set_cache(Some(root.join("cache")));
        // Asked for in one frame, as by a window with cards for them all:
        // every picture is kept, whatever the cap.
        for file in &files {
            thumbnails.get(&ctx, file, time_of(file));
        }
        assert!(thumbnails.wait(&ctx, Duration::from_secs(120)));
        thumbnails.poll(&ctx);
        assert_eq!(thumbnails.textures(), files.len());
        // The next frame only the first five cards are still shown: the
        // pictures shown longest ago go, down to the cap.
        for file in &files[..5] {
            thumbnails.get(&ctx, file, time_of(file));
        }
        thumbnails.poll(&ctx);
        assert_eq!(thumbnails.textures(), MOST_TEXTURES);
        for file in &files[..5] {
            let thumb = thumbnails.get(&ctx, file, time_of(file));
            assert!(matches!(thumb, Thumb::Ready(_)), "{file:?}");
        }
        // A card that comes back for a picture that went has it again,
        // from the cache folder.
        let gone = files
            .iter()
            .find(|file| !matches!(thumbnails.known.get(*file), Some((_, Thumb::Ready(_)))))
            .unwrap()
            .clone();
        assert!(matches!(
            thumbnails.get(&ctx, &gone, time_of(&gone)),
            Thumb::Waiting
        ));
        assert!(thumbnails.wait(&ctx, Duration::from_secs(60)));
        assert!(matches!(
            thumbnails.get(&ctx, &gone, time_of(&gone)),
            Thumb::Ready(_)
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_picture_is_wanted_while_its_card_keeps_asking() {
        let root = scratch("wanted");
        let file = demo_copies(&root, 1).remove(0);
        let ctx = Context::default();
        let mut thumbnails = Thumbnails::new(FontLibrary::bundled());
        let wanted = |thumbnails: &Thumbnails| thumbnails.wanted.lock().unwrap().contains(&file);
        thumbnails.get(&ctx, &file, time_of(&file));
        assert!(wanted(&thumbnails));
        // Asked in the last frame: still wanted. Not asked in the frame
        // after that: no longer.
        thumbnails.poll(&ctx);
        assert!(wanted(&thumbnails));
        thumbnails.get(&ctx, &file, time_of(&file));
        thumbnails.poll(&ctx);
        assert!(wanted(&thumbnails), "it asked again");
        thumbnails.poll(&ctx);
        assert!(!wanted(&thumbnails));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_thread_makes_nothing_for_a_card_that_left_the_screen() {
        let root = scratch("skip");
        let files = demo_copies(&root, 3);
        let (work, jobs) = channel();
        let (done, results) = channel();
        let wanted = Wanted::default();
        wanted.lock().unwrap().insert(files[0].clone());
        for file in &files {
            work.send(Work::Make {
                path: file.clone(),
                modified: time_of(file),
                cache: None,
            })
            .unwrap();
        }
        drop(work);
        // Runs until the jobs are all done.
        run(
            &jobs,
            &done,
            &FontLibrary::bundled(),
            &Context::default(),
            &wanted,
        );
        drop(done);
        let made: Vec<(PathBuf, bool)> = results
            .iter()
            .map(|done| (done.path, matches!(done.outcome, Outcome::Made { .. })))
            .collect();
        assert_eq!(
            made,
            [
                (files[0].clone(), true),
                (files[1].clone(), false),
                (files[2].clone(), false)
            ]
        );

        // What was skipped is forgotten, not waited for: asking again
        // starts it again.
        let ctx = Context::default();
        let mut thumbnails = Thumbnails::new(FontLibrary::bundled());
        let time = time_of(&files[1]);
        thumbnails
            .known
            .insert(files[1].clone(), (time, Thumb::Waiting));
        thumbnails.take(
            &ctx,
            Done {
                path: files[1].clone(),
                modified: time,
                outcome: Outcome::Skipped,
            },
        );
        assert!(!thumbnails.is_waiting());
        assert!(thumbnails.known.is_empty());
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
