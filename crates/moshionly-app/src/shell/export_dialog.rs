//! The Export dialog: which artboard, in which format and how, then a
//! progress bar with Cancel, and at the end the file's size and a way to
//! find it.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Context, DragValue, ProgressBar, RichText, ScrollArea, Ui};
use moshionly_core::NodeId;
use moshionly_export::{Availability, Exported, Format, Phase, Quality, availability};

use super::Shell;
use crate::{
    editor::describe::readable,
    export::{
        ExportRun, ExportSetup, FRAME_RATES, GifLoop, RunOutcome, SCALES, file_manager_name,
        file_size, reveal,
    },
    theme::Theme,
    widgets::{
        ButtonKind, Dropdown, ModalFrame, TextButton, Toast, modal_footer, property_row, segmented,
    },
};

/// The Export dialog while it is open.
pub(super) struct ExportDialog {
    setup: ExportSetup,
    /// Every format, and why one cannot be written right now.
    availability: Vec<Availability>,
    stage: Stage,
}

/// Where the dialog is in an export.
enum Stage {
    /// The person is choosing.
    Choosing,
    /// The file is being written.
    Running {
        run: ExportRun,
        /// What is being written, for the dialog's words.
        label: String,
    },
    /// The file was written.
    Done(Exported),
    /// It failed.
    Failed(String),
}

impl ExportDialog {
    /// What the dialog shows for the export being set up, for tests.
    pub(super) fn setup(&self) -> &ExportSetup {
        &self.setup
    }

    /// Whether the dialog's file is being written.
    pub(super) fn is_running(&self) -> bool {
        matches!(self.stage, Stage::Running { .. })
    }
}

impl Shell {
    /// Opens the Export dialog on the current artboard, with the choices
    /// left last time. Formats that need a missing program are offered
    /// with the reason they cannot be used. While a file is being written
    /// the dialog stays on that export, with its progress and Cancel.
    pub fn open_export_dialog(&mut self) {
        if self.is_exporting() {
            return;
        }
        let document = Arc::clone(self.editor.document());
        let Some(artboard) = self
            .editor
            .artboard()
            .cloned()
            .or_else(|| document.artboards().first().cloned())
        else {
            self.toasts
                .push(Toast::info("Add a scene first: there is nothing to export"));
            return;
        };
        let availability = availability();
        let mut choices = self.settings.export.clone();
        let usable = |format: Format| {
            availability
                .iter()
                .any(|a| a.format == format && a.is_available())
        };
        if !usable(choices.format()) {
            choices.set_format(Format::Mp4);
        }
        self.export = Some(ExportDialog {
            setup: ExportSetup {
                choices,
                artboard,
                range: None,
                playhead: self.editor.playhead(),
            },
            availability,
            stage: Stage::Choosing,
        });
    }

    /// Whether the Export dialog is open.
    pub fn is_export_dialog_open(&self) -> bool {
        self.export.is_some()
    }

    /// Whether the Export dialog is writing a file.
    pub fn is_exporting(&self) -> bool {
        self.export.as_ref().is_some_and(ExportDialog::is_running)
    }

    /// The export being set up in the open Export dialog.
    pub fn export_setup(&self) -> Option<&ExportSetup> {
        self.export.as_ref().map(ExportDialog::setup)
    }

    /// The export being set up, to change its choices as the dialog does.
    pub fn export_setup_mut(&mut self) -> Option<&mut ExportSetup> {
        self.export.as_mut().map(|dialog| &mut dialog.setup)
    }

    /// Starts writing the export being set up to `destination`, off the UI
    /// thread, and remembers the choices for next time.
    pub fn start_export(&mut self, destination: PathBuf, window: Option<&Context>) {
        let document = Arc::clone(self.editor.document());
        let project = self.editor.project_file().map(ToOwned::to_owned);
        let renderer = self.editor.renderer().clone();
        let Some(dialog) = self.export.as_mut() else {
            return;
        };
        self.settings.export = dialog.setup.choices.clone();
        let mut job = dialog
            .setup
            .job(document, destination)
            .with_renderer(renderer);
        if let Some(project) = project {
            job = job.with_project_file(project);
        }
        let label = format!("{} as {}", job_name(&job.destination), job.format.label());
        dialog.stage = Stage::Running {
            run: ExportRun::start(job, window.cloned()),
            label,
        };
    }

    /// How the running export ended, once it has: the dialog moves on to
    /// say so. [`show`](Shell::show) calls this every frame.
    pub fn poll_export(&mut self) -> Option<RunOutcome> {
        let dialog = self.export.as_mut()?;
        let Stage::Running { run, .. } = &dialog.stage else {
            return None;
        };
        let outcome = run.outcome()?;
        dialog.stage = match &outcome {
            RunOutcome::Done(exported) => Stage::Done(exported.clone()),
            RunOutcome::Cancelled => {
                self.toasts.push(Toast::info("Export cancelled"));
                Stage::Choosing
            }
            RunOutcome::Failed(message) => {
                Stage::Failed(sentence(&readable(self.editor.document(), message)))
            }
        };
        Some(outcome)
    }

    /// Stops the running export, if there is one.
    pub fn cancel_export(&mut self) {
        if let Some(ExportDialog {
            stage: Stage::Running { run, .. },
            ..
        }) = &self.export
        {
            run.cancel();
        }
    }

    /// The Export dialog, while it is open.
    pub(super) fn export_dialog(&mut self, ctx: &Context) {
        self.poll_export();
        let document = Arc::clone(self.editor.document());
        let project_name = self.project_name();
        let Some(dialog) = self.export.as_mut() else {
            return;
        };
        let mut action = None;
        let shown = ModalFrame::new("Export").width(440.0).show(ctx, |ui| {
            action = match &mut dialog.stage {
                Stage::Choosing => choosing(ui, &mut dialog.setup, &dialog.availability, &document),
                Stage::Running { run, label } => running(ui, run, label),
                Stage::Done(exported) => done(ui, exported, &document),
                Stage::Failed(message) => failed(ui, message),
            };
        });
        let running = matches!(dialog.stage, Stage::Running { .. });
        let format = dialog.setup.choices.format();
        let artboard = dialog.setup.artboard.clone();
        if shown.close_requested && action.is_none() {
            action = Some(if running {
                Action::Cancel
            } else {
                Action::Close
            });
        }
        match action {
            None => {}
            Some(Action::Close) => {
                self.cancel_export();
                self.export = None;
            }
            Some(Action::Cancel) => self.cancel_export(),
            Some(Action::Back) => {
                if let Some(dialog) = self.export.as_mut() {
                    dialog.stage = Stage::Choosing;
                }
            }
            Some(Action::Reveal(path)) => {
                if let Err(error) = reveal(&path) {
                    self.toasts.push(Toast::error(format!(
                        "The file could not be shown: {error}"
                    )));
                }
            }
            Some(Action::Export) => {
                let name = document
                    .get(&artboard)
                    .map(|node| node.name().trim().to_owned())
                    .filter(|name| !name.is_empty())
                    .unwrap_or(project_name);
                match self.dialogs.export_to_answer(&name, format) {
                    crate::dialogs::DialogAnswer::Chosen(destination) => {
                        self.start_export(destination, Some(ctx));
                    }
                    crate::dialogs::DialogAnswer::Cancelled => {}
                    crate::dialogs::DialogAnswer::Unavailable => {
                        // The whole path, named as the file chooser would.
                        let file = match format.extension() {
                            Some(extension) => crate::dialogs::file_name(&name, extension),
                            None => crate::dialogs::folder_name(&name),
                        };
                        let typed = self.typed_suggestion(&file);
                        self.ask_for_path(super::files::PathJob::Export, typed);
                    }
                }
            }
        }
    }
}

/// What a button in the dialog asked for.
enum Action {
    Export,
    Cancel,
    Back,
    Close,
    Reveal(PathBuf),
}

/// The choices: artboard, format, size, frame rate, quality, background,
/// time range and GIF loop, with what will be written.
fn choosing(
    ui: &mut Ui,
    setup: &mut ExportSetup,
    availability: &[Availability],
    document: &moshionly_core::Document,
) -> Option<Action> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let mut action = None;

    let artboards: Vec<NodeId> = document.artboards().to_vec();
    if artboards.len() > 1 {
        let names: Vec<String> = artboards
            .iter()
            .map(|id| {
                document
                    .get(id)
                    .map(crate::editor::describe::display_name)
                    .unwrap_or_else(|| "Scene".to_owned())
            })
            .collect();
        let options: Vec<(usize, &str)> = names
            .iter()
            .enumerate()
            .map(|(index, name)| (index, name.as_str()))
            .collect();
        let mut index = artboards
            .iter()
            .position(|id| *id == setup.artboard)
            .unwrap_or(0);
        property_row(ui, "Scene", |ui| {
            if Dropdown::new(&mut index, "Scene", &options)
                .show(ui)
                .changed()
            {
                setup.artboard = artboards[index].clone();
                setup.range = None;
            }
        });
    }

    let formats: Vec<(Format, &str)> = availability
        .iter()
        .filter(|a| a.is_available())
        .map(|a| (a.format, a.format.label()))
        .collect();
    let mut format = setup.choices.format();
    property_row(ui, "Format", |ui| {
        if Dropdown::new(&mut format, "Format", &formats)
            .show(ui)
            .changed()
        {
            setup.choices.set_format(format);
        }
    });
    for missing in availability.iter().filter_map(|a| a.missing.as_deref()) {
        ui.label(
            RichText::new(missing)
                .font(theme.small())
                .color(c.text_tertiary),
        );
    }

    let mut scale = SCALES
        .iter()
        .position(|(value, _)| (*value - setup.choices.scale()).abs() < 1e-9)
        .unwrap_or(1);
    let scale_options: Vec<(usize, &str)> = SCALES
        .iter()
        .enumerate()
        .map(|(i, (_, label))| (i, *label))
        .collect();
    property_row(ui, "Size", |ui| {
        if segmented(ui, &mut scale, &scale_options).changed() {
            setup.choices.scale = SCALES[scale].0;
        }
    });

    if format.is_animated() {
        let mut rate = FRAME_RATES
            .iter()
            .position(|(fps, _)| (*fps - setup.choices.fps).abs() < 1e-9)
            .unwrap_or(4);
        let rate_options: Vec<(usize, &str)> = FRAME_RATES
            .iter()
            .enumerate()
            .map(|(i, (_, label))| (i, *label))
            .collect();
        property_row(ui, "Frame rate", |ui| {
            if Dropdown::new(&mut rate, "Frame rate", &rate_options)
                .show(ui)
                .changed()
            {
                setup.choices.fps = FRAME_RATES[rate].0;
            }
        });
    }

    if format.draws_pixels() && format.is_animated() && format != Format::PngSequence {
        let mut quality = setup.choices.quality();
        property_row(ui, "Quality", |ui| {
            if segmented(
                ui,
                &mut quality,
                &[
                    (Quality::Draft, "Draft"),
                    (Quality::Standard, "Standard"),
                    (Quality::High, "High"),
                ],
            )
            .changed()
            {
                setup.choices.set_quality(quality);
            }
        });
    }

    if format == Format::Gif {
        let mut gif_loop = setup.choices.gif_loop;
        property_row(ui, "Plays", |ui| {
            if Dropdown::new(&mut gif_loop, "Plays", &GifLoop::OFFERED)
                .show(ui)
                .changed()
            {
                setup.choices.gif_loop = gif_loop;
            }
        });
        // Grain changes every pixel, which a GIF cannot pack small.
        if has_film_grain(document, &setup.artboard) {
            ui.label(
                RichText::new(GRAIN_IN_GIF)
                    .font(theme.small())
                    .color(c.text_secondary),
            );
        }
    }

    let mut transparent = setup.choices.transparent && format.supports_transparency();
    let checkbox = ui.add_enabled(
        format.supports_transparency(),
        egui::Checkbox::new(
            &mut transparent,
            RichText::new("Transparent background").font(theme.body()),
        ),
    );
    if format.supports_transparency() {
        if checkbox.changed() {
            setup.choices.transparent = transparent;
        }
    } else {
        let note = transparency_note(format, availability);
        checkbox.on_disabled_hover_text(&note);
        ui.label(
            RichText::new(&note)
                .font(theme.small())
                .color(c.text_secondary),
        );
        let webm = availability
            .iter()
            .any(|item| item.format == Format::WebM && item.is_available());
        if webm
            && ui
                .add(
                    egui::Label::new(
                        RichText::new("Switch to WebM")
                            .font(theme.small())
                            .color(c.accent_text)
                            .underline(),
                    )
                    .sense(egui::Sense::click()),
                )
                .clicked()
        {
            setup.choices.set_format(Format::WebM);
        }
    }

    if format.supports_sound() && has_sound(document, &setup.artboard) {
        ui.checkbox(
            &mut setup.choices.sound,
            RichText::new("Include sound").font(theme.body()),
        );
    }

    if format.is_animated() {
        let length = moshionly_core::eval::duration_of(document, &setup.artboard).unwrap_or(0.0);
        let mut part = setup.range.is_some();
        if ui
            .checkbox(
                &mut part,
                RichText::new("Only part of the scene").font(theme.body()),
            )
            .changed()
        {
            setup.range = part.then_some((0.0, length));
        }
        if let Some((start, end)) = &mut setup.range {
            let (mut from, mut to) = (*start / 1000.0, *end / 1000.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("From")
                        .font(theme.body())
                        .color(c.text_secondary),
                );
                ui.add(
                    DragValue::new(&mut from)
                        .range(0.0..=(length / 1000.0))
                        .speed(0.05)
                        .suffix(" s"),
                );
                ui.label(
                    RichText::new("to")
                        .font(theme.body())
                        .color(c.text_secondary),
                );
                ui.add(
                    DragValue::new(&mut to)
                        .range(0.0..=(length / 1000.0).max(from))
                        .speed(0.05)
                        .suffix(" s"),
                );
            });
            *start = from * 1000.0;
            *end = to * 1000.0;
        }
    } else {
        ui.checkbox(
            &mut setup.choices.still_at_playhead,
            RichText::new("The moment at the playhead, rather than the design at rest")
                .font(theme.body()),
        );
    }

    let plan = setup.settings().plan(format, document, &setup.artboard);
    let ready = plan.is_ok();
    match plan {
        Ok(plan) => {
            let mut summary = format!("{} × {} px", plan.width, plan.height);
            if let Some(duration) = plan.duration_ms() {
                summary.push_str(&format!(
                    " · {} frames · {:.1} s",
                    plan.frame_count(),
                    duration / 1000.0
                ));
            }
            if plan.sound {
                summary.push_str(" · with sound");
            }
            ui.label(
                RichText::new(summary)
                    .font(theme.body())
                    .color(c.text_secondary),
            );
        }
        Err(error) => {
            ui.label(
                RichText::new(sentence(&error.to_string()))
                    .font(theme.body())
                    .color(c.danger),
            );
        }
    }

    modal_footer(ui, |ui| {
        if ui
            .add_enabled(ready, TextButton::primary("Export…"))
            .clicked()
        {
            action = Some(Action::Export);
        }
        if ui.add(TextButton::new("Cancel")).clicked() {
            action = Some(Action::Close);
        }
    });
    action
}

/// Said when a GIF is chosen for a scene with film grain.
const GRAIN_IN_GIF: &str = "Film grain makes GIFs large. MP4 or WebM stay much smaller.";

/// Whether anything in `artboard` is drawn with film grain: a layer with
/// noise, a noise action, or an instance of a component that has either.
fn has_film_grain(document: &moshionly_core::Document, artboard: &NodeId) -> bool {
    use moshionly_core::{Family, NodeType};
    let mut looked = std::collections::HashSet::new();
    let mut boxes = vec![artboard.clone()];
    while let Some(id) = boxes.pop() {
        if !looked.insert(id.clone()) {
            continue;
        }
        for (_, node) in document.walk(&id, Family::Layer) {
            let grain = node
                .layer()
                .and_then(|layer| layer.noise.as_ref())
                .is_some_and(|noise| noise.amount > 0.0);
            let animated = document
                .animations_targeting(&node.id)
                .iter()
                .any(|action| action.node_type() == NodeType::Noise);
            if grain || animated {
                return true;
            }
            if let Some(component) = node.component() {
                boxes.push(component.clone());
            }
        }
    }
    false
}

/// Whether sound plays anywhere on the timeline of `artboard`.
fn has_sound(document: &moshionly_core::Document, artboard: &NodeId) -> bool {
    let length = moshionly_core::eval::duration_of(document, artboard).unwrap_or(0.0);
    !moshionly_core::eval::sounds(document, artboard, 0.0, length).is_empty()
}

/// The progress bar with Cancel.
fn running(ui: &mut Ui, run: &ExportRun, label: &str) -> Option<Action> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let mut action = None;
    ui.label(
        RichText::new(format!("Exporting {label}…"))
            .font(theme.body_strong())
            .color(c.text),
    );
    let progress = run.progress();
    let fraction = progress.map_or(0.0, |p| p.fraction()) as f32;
    let words = match progress {
        _ if run.is_cancelling() => "Stopping…".to_owned(),
        None => "Getting ready…".to_owned(),
        Some(p) if p.phase == Phase::Preparing => "Getting ready…".to_owned(),
        Some(p) if matches!(p.phase, Phase::Encoding | Phase::Finishing) => {
            "Finishing the file…".to_owned()
        }
        Some(p) => format!("Frame {} of {}", p.frames_done, p.frames_total),
    };
    progress_bar(ui, fraction);
    ui.label(
        RichText::new(words)
            .font(theme.small())
            .color(c.text_secondary),
    );
    modal_footer(ui, |ui| {
        if ui
            .add_enabled(!run.is_cancelling(), TextButton::new("Cancel"))
            .clicked()
        {
            action = Some(Action::Cancel);
        }
    });
    action
}

/// The bar that shows how far the export is, filled in grey: the accent
/// is not for state.
fn progress_bar(ui: &mut Ui, fraction: f32) {
    let c = &Theme::of(ui).color;
    ui.add(
        ProgressBar::new(fraction)
            .desired_width(ui.available_width())
            .fill(c.text_secondary),
    );
}

/// The file's size, where it is, and Lottie's warnings.
fn done(ui: &mut Ui, exported: &Exported, document: &moshionly_core::Document) -> Option<Action> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let mut action = None;
    ui.label(
        RichText::new(format!(
            "Exported {} ({})",
            job_name(&exported.path),
            file_size(exported.bytes)
        ))
        .font(theme.body_strong())
        .color(c.text),
    );
    ui.label(
        RichText::new(exported.path.display().to_string())
            .font(theme.small())
            .color(c.text_secondary),
    );
    if !exported.warnings.is_empty() {
        ui.label(
            RichText::new("Drawn differently from the design:")
                .font(theme.body_medium())
                .color(c.text),
        );
        ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
            for warning in &exported.warnings {
                ui.label(
                    RichText::new(sentence(&readable(document, warning)))
                        .font(theme.small())
                        .color(c.text_secondary),
                );
            }
        });
    }
    modal_footer(ui, |ui| {
        if ui.add(TextButton::primary("Done")).clicked() {
            action = Some(Action::Close);
        }
        let reveal = format!("Show in {}", file_manager_name());
        if ui
            .add(TextButton::new(&reveal).kind(ButtonKind::Quiet))
            .clicked()
        {
            action = Some(Action::Reveal(exported.path.clone()));
        }
    });
    action
}

/// Why the export failed.
fn failed(ui: &mut Ui, message: &str) -> Option<Action> {
    let theme = Theme::of(ui);
    let mut action = None;
    ui.label(
        RichText::new("The export did not finish")
            .font(theme.body_strong())
            .color(theme.color.text),
    );
    ui.label(
        RichText::new(message)
            .font(theme.body())
            .color(theme.color.danger),
    );
    modal_footer(ui, |ui| {
        if ui.add(TextButton::primary("Back")).clicked() {
            action = Some(Action::Back);
        }
        if ui.add(TextButton::new("Close")).clicked() {
            action = Some(Action::Close);
        }
    });
    action
}

/// Why `format` cannot be transparent, and which of the formats that can
/// be written now can be: "MP4 can't be transparent. PNG, GIF, … can."
fn transparency_note(format: Format, availability: &[Availability]) -> String {
    let can: Vec<&str> = availability
        .iter()
        .filter(|a| a.is_available() && a.format.supports_transparency())
        .map(|a| a.format.label())
        .collect();
    format!(
        "{} can't be transparent. {} can.",
        format.label(),
        listed(&can)
    )
}

/// Words in a list people read: "a", "a and b", "a, b and c".
fn listed(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The file or folder name of an export, in quotes.
fn job_name(path: &std::path::Path) -> String {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    format!("“{name}”")
}

/// A message as a sentence: a capital at the start and a full stop at the
/// end.
fn sentence(message: &str) -> String {
    let message = message.trim();
    let mut chars = message.chars();
    let mut text: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => return String::new(),
    };
    if !text.ends_with(['.', '!', '?']) {
        text.push('.');
    }
    text
}

#[cfg(test)]
mod tests {
    use moshionly_core::io;

    use super::*;

    /// Two scenes: `plain` with a rectangle, and `copied` with an instance
    /// of a component in `plain`, plus the nodes in `more`.
    fn scenes(more: &str) -> moshionly_core::Document {
        io::parse(&format!(
            r##"{{"format":"moshionly","version":4,"name":"Grain","nodes":[
            {{"id":"plain","parent":null,"index":"a0","type":"artboard"}},
            {{"id":"box","parent":"plain","index":"a0","type":"rect","width":10,"height":10}},
            {{"id":"main","parent":"plain","index":"a1","type":"component","width":10,"height":10}},
            {{"id":"dot","parent":"main","index":"a0","type":"ellipse","width":4,"height":4}},
            {{"id":"copied","parent":null,"index":"a1","type":"artboard"}},
            {{"id":"copy","parent":"copied","index":"a0","type":"instance","component":"main",
             "width":10,"height":10}}
            {more}
            ]}}"##
        ))
        .unwrap()
    }

    /// Every filled rectangle `shapes` paint, however deeply they are nested.
    fn fills(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::Color32> {
        fn walk(shape: &egui::Shape, found: &mut Vec<egui::Color32>) {
            match shape {
                egui::Shape::Rect(rect) => found.push(rect.fill),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in shapes {
            walk(&clipped.shape, &mut found);
        }
        found
    }

    #[test]
    fn the_progress_bar_fills_in_grey_not_blue() {
        for (mode, theme) in [
            (crate::theme::ThemeMode::Light, Theme::light()),
            (crate::theme::ThemeMode::Dark, Theme::dark()),
        ] {
            let ctx = Context::default();
            crate::theme::install(&ctx);
            crate::theme::set_mode(&ctx, mode);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(300.0, 100.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    // The context's own theme picks the palette.
                    let palette = &Theme::of(ui).color;
                    assert_eq!(palette, &theme.color, "the theme under test");
                    progress_bar(ui, 0.5);
                },
            );
            let fills = fills(&output.shapes);
            // The filled half is the grey, give or take the rounding of a
            // trip through linear colour.
            let near = |a: u8, b: u8| a.abs_diff(b) <= 2;
            let grey = theme.color.text_secondary;
            assert!(
                fills.iter().any(|fill| near(fill.r(), grey.r())
                    && near(fill.g(), grey.g())
                    && near(fill.b(), grey.b())),
                "no grey fill, dark={}: {fills:?}",
                theme.dark
            );
            assert!(
                fills
                    .iter()
                    .all(|fill| i32::from(fill.b()) - i32::from(fill.r()) < 14),
                "a blue fill, dark={}: {fills:?}",
                theme.dark
            );
            output.shapes.clear();
            output.drop_without_applying_deltas();
        }
    }

    #[test]
    fn film_grain_is_found_on_layers_actions_and_inside_copies() {
        let (plain, copied) = (NodeId::from("plain"), NodeId::from("copied"));
        let none = scenes("");
        assert!(!has_film_grain(&none, &plain));
        assert!(!has_film_grain(&none, &copied));

        let mut grain = none.clone();
        grain
            .apply(&[moshionly_core::Edit::set(
                NodeId::from("box"),
                "noise",
                serde_json::json!({ "amount": 0.3 }),
            )])
            .unwrap();
        assert!(has_film_grain(&grain, &plain));
        assert!(
            !has_film_grain(&grain, &copied),
            "the box is not in the copy"
        );

        // Grain inside the component shows in its copies too.
        let mut inside = none.clone();
        inside
            .apply(&[moshionly_core::Edit::set(
                NodeId::from("dot"),
                "noise",
                serde_json::json!({ "amount": 0.3 }),
            )])
            .unwrap();
        assert!(has_film_grain(&inside, &copied));

        // An action that brings grain in.
        let animated = scenes(
            r#",{"id":"fizz","parent":"plain","index":"a2","type":"noise","target":"box",
              "start":0,"end":500,"to":{"amount":0.5}}"#,
        );
        assert!(has_film_grain(&animated, &plain));
        assert!(!has_film_grain(&animated, &copied));
    }

    #[test]
    fn the_mp4_note_names_the_formats_that_can_be_transparent() {
        let everything: Vec<Availability> = Format::ALL
            .into_iter()
            .map(|format| Availability {
                format,
                missing: None,
            })
            .collect();
        assert_eq!(
            transparency_note(Format::Mp4, &everything),
            "MP4 can't be transparent. PNG, PNG sequence, GIF, WebM, ProRes 4444 and Lottie can."
        );
        // Without ffmpeg, only what can be written is offered.
        assert_eq!(
            transparency_note(
                Format::Mp4,
                &moshionly_export::available::availability_with(None)
            ),
            "MP4 can't be transparent. PNG, PNG sequence, GIF and Lottie can."
        );
        assert_eq!(listed(&[]), "");
        assert_eq!(listed(&["WebM"]), "WebM");
        assert_eq!(listed(&["GIF", "WebM"]), "GIF and WebM");
    }
}
