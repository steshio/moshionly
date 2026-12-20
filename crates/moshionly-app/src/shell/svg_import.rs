//! Bringing SVG files and pasted SVG code in as layers.
//!
//! Reading an SVG can take seconds when it has thousands of shapes, so it is
//! done on another thread while the window stays alive. Each file or paste
//! is a [`SvgJob`]; every frame [`Shell::receive_svgs`] adds the layers of the
//! jobs that finished, each as one undo step, and says what was left out. A
//! job that takes more than [`SLOW`] gets a message saying it is at work,
//! which goes away when it is done.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::{Context, Pos2};
use moshionly_svg::{Import, Options};

use super::Shell;
use crate::widgets::Toast;

/// How long an SVG may take before the person is told it is being read.
const SLOW: Duration = Duration::from_millis(400);

/// How often to look again while an SVG is being read.
const LOOK_AGAIN: Duration = Duration::from_millis(60);

/// How far each file of several added together is moved from the one before,
/// as images are, so none hides another.
const FAN: f32 = 24.0;

/// What the group of pasted SVG code is called.
pub(super) const PASTED_NAME: &str = "Pasted SVG";

/// An SVG being read on another thread.
pub(super) struct SvgJob {
    /// The file's name, or [`PASTED_NAME`].
    name: String,
    /// Where on the canvas the person put it, if they did.
    at: Option<Pos2>,
    /// Which of the files added together this is, from 0.
    place: usize,
    started: Instant,
    /// Whether the person was told it takes a while.
    told: bool,
    done: Receiver<Result<Import, String>>,
    /// What the thread answered, kept until the jobs before this one have
    /// been added.
    answer: Option<Result<Import, String>>,
}

impl SvgJob {
    /// What is said while the job runs.
    fn working_message(&self) -> String {
        format!("Reading {}…", self.name)
    }
}

impl Shell {
    /// Reads SVG files and places each as a group of layers, centred on `at`
    /// (the canvas point they were dropped on) or on the current artboard,
    /// each a little further along than the one before. `first` is how many
    /// pictures were placed from that spot already, so that they do not hide
    /// these.
    pub(super) fn import_svgs(
        &mut self,
        ctx: &Context,
        paths: &[&Path],
        at: Option<Pos2>,
        first: usize,
    ) {
        for (n, path) in paths.iter().enumerate() {
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            let options = Options {
                name: name.clone(),
                folder: path.parent().map(Path::to_owned),
                ..Options::default()
            };
            let path: PathBuf = (*path).to_owned();
            self.start_svg(ctx, name, at, first + n, move || {
                std::fs::read(&path)
                    .map_err(|error| error.to_string())
                    .and_then(|data| read_svg(&data, &options))
            });
        }
    }

    /// Reads SVG code that was pasted, and places it as a group called
    /// [`PASTED_NAME`].
    pub(super) fn import_svg_text(&mut self, ctx: &Context, text: &str, at: Option<Pos2>) {
        let text = text.to_owned();
        let options = Options {
            name: PASTED_NAME.to_owned(),
            ..Options::default()
        };
        self.start_svg(ctx, PASTED_NAME.to_owned(), at, 0, move || {
            read_svg(text.as_bytes(), &options)
        });
    }

    /// Runs `read` on another thread, and keeps what it makes for
    /// [`receive_svgs`](Self::receive_svgs).
    fn start_svg(
        &mut self,
        ctx: &Context,
        name: String,
        at: Option<Pos2>,
        place: usize,
        read: impl FnOnce() -> Result<Import, String> + Send + 'static,
    ) {
        let (send, done) = mpsc::channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            // The window may be gone by now; nobody needs the answer then.
            let _ = send.send(read());
            wake.request_repaint();
        });
        self.svg_jobs.push(SvgJob {
            name,
            at,
            place,
            started: Instant::now(),
            told: false,
            done,
            answer: None,
        });
        ctx.request_repaint_after(LOOK_AGAIN);
    }

    /// Adds the SVGs that were read since the last frame, and keeps an eye
    /// on those that are still being read. Called every frame.
    pub(super) fn receive_svgs(&mut self, ctx: &Context) {
        if self.svg_jobs.is_empty() {
            return;
        }
        let mut waiting: Vec<SvgJob> = Vec::new();
        for mut job in std::mem::take(&mut self.svg_jobs) {
            if job.answer.is_none() {
                match job.done.try_recv() {
                    Ok(answer) => job.answer = Some(answer),
                    Err(TryRecvError::Empty) => {
                        if !job.told && job.started.elapsed() >= SLOW {
                            job.told = true;
                            self.toasts.push(Toast {
                                duration: f64::INFINITY,
                                ..Toast::info(job.working_message())
                            });
                        }
                    }
                    Err(TryRecvError::Disconnected) => {
                        job.answer = Some(Err("it could not be read".to_owned()));
                    }
                }
                if job.answer.is_some() {
                    self.toasts.dismiss(&job.working_message());
                }
            }
            // Files are added in the order they were given, whichever is
            // read first, so that the last one is on top and selected.
            let answer = match job.answer.take() {
                Some(answer) if waiting.is_empty() => answer,
                other => {
                    job.answer = other;
                    waiting.push(job);
                    continue;
                }
            };
            match answer.and_then(|svg| self.add_svg(&job, svg)) {
                Ok(()) => {}
                Err(problem) => self.toasts.push(Toast::error(format!(
                    "Could not use {}: {problem}",
                    job.name
                ))),
            }
        }
        self.svg_jobs = waiting;
        if !self.svg_jobs.is_empty() {
            ctx.request_repaint_after(LOOK_AGAIN);
        }
    }

    /// Whether an SVG is still being read.
    pub fn is_reading_svg(&self) -> bool {
        !self.svg_jobs.is_empty()
    }

    /// Puts what a job read on the canvas, and says what was left out.
    fn add_svg(&mut self, job: &SvgJob, svg: Import) -> Result<(), String> {
        let left_out = svg.left_out.message();
        let offset = egui::Vec2::splat(FAN) * job.place as f32;
        self.editor.add_svg(svg, job.at, offset)?;
        if let Some(sentence) = left_out {
            self.toasts
                .push(Toast::info(format!("{}: {sentence}", job.name)));
        }
        Ok(())
    }
}

/// Reads `data` as an SVG, with the problem in words.
fn read_svg(data: &[u8], options: &Options) -> Result<Import, String> {
    moshionly_svg::import(data, options).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use moshionly_render::{AssetLoader, FontLibrary, Renderer};

    use super::*;
    use crate::settings::Settings;
    use crate::shell::untitled_session;

    fn texts(shell: &Shell) -> Vec<String> {
        shell
            .toasts
            .iter()
            .map(|toast| toast.text.clone())
            .collect()
    }

    #[test]
    fn a_slow_svg_is_announced_while_it_is_read_and_the_message_goes_when_it_is_done() {
        let ctx = Context::default();
        let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
        let mut shell = Shell::headless(Settings::default(), untitled_session(), renderer);
        shell.start_svg(&ctx, "slow.svg".to_owned(), None, 0, || {
            std::thread::sleep(SLOW * 3);
            Err("it took long".to_owned())
        });

        // At first nothing is said.
        shell.receive_svgs(&ctx);
        assert!(shell.is_reading_svg());
        assert!(texts(&shell).is_empty());

        // Then the person is told it is at work, once.
        let deadline = Instant::now() + Duration::from_secs(10);
        while texts(&shell).is_empty() {
            assert!(Instant::now() < deadline, "no message came");
            std::thread::sleep(Duration::from_millis(10));
            shell.receive_svgs(&ctx);
        }
        assert_eq!(texts(&shell), ["Reading slow.svg…"]);
        shell.receive_svgs(&ctx);
        assert_eq!(texts(&shell).len(), 1);

        // When it is over that goes, and what happened is said.
        while shell.is_reading_svg() {
            assert!(Instant::now() < deadline, "it never finished");
            std::thread::sleep(Duration::from_millis(10));
            shell.receive_svgs(&ctx);
        }
        assert_eq!(texts(&shell), ["Could not use slow.svg: it took long"]);
    }

    #[test]
    fn a_job_whose_thread_gave_up_is_reported_and_dropped() {
        let ctx = Context::default();
        let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
        let mut shell = Shell::headless(Settings::default(), untitled_session(), renderer);
        shell.start_svg(&ctx, "odd.svg".to_owned(), None, 0, || panic!("on purpose"));
        let deadline = Instant::now() + Duration::from_secs(10);
        while shell.is_reading_svg() {
            assert!(Instant::now() < deadline, "it never finished");
            std::thread::sleep(Duration::from_millis(10));
            shell.receive_svgs(&ctx);
        }
        assert_eq!(
            texts(&shell),
            ["Could not use odd.svg: it could not be read"]
        );
    }

    #[test]
    fn files_are_added_in_the_order_they_were_given_whichever_is_read_first() {
        let ctx = Context::default();
        let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
        let mut shell = Shell::headless(Settings::default(), untitled_session(), renderer);
        shell.start_svg(&ctx, "first.svg".to_owned(), None, 0, || {
            std::thread::sleep(Duration::from_millis(300));
            Err("one".to_owned())
        });
        shell.start_svg(&ctx, "second.svg".to_owned(), None, 1, || {
            Err("two".to_owned())
        });

        // The second is read at once, and waits for the first.
        std::thread::sleep(Duration::from_millis(100));
        shell.receive_svgs(&ctx);
        assert!(shell.is_reading_svg());
        assert!(texts(&shell).is_empty());

        let deadline = Instant::now() + Duration::from_secs(10);
        while shell.is_reading_svg() {
            assert!(Instant::now() < deadline, "it never finished");
            std::thread::sleep(Duration::from_millis(10));
            shell.receive_svgs(&ctx);
        }
        assert_eq!(
            texts(&shell),
            [
                "Could not use first.svg: one",
                "Could not use second.svg: two"
            ]
        );
    }
}
