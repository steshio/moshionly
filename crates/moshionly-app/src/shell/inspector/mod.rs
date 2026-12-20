//! The right panel's tab strip, and the inspector under its Design and
//! Animate tabs. (Its third tab, Vibe, is the chat, which the shell draws.)
//!
//! The Design tab edits how the selected layers look at rest. Every change
//! goes through the editor as an edit; a value scrubbed or typed into a
//! field, or a colour dragged in a picker, is one undo step. Values that
//! differ across the selection show as mixed, and setting one sets it on
//! every selected layer that has it.

mod action;
mod animate;
mod arrange;
mod component;
mod design;
mod easing;
mod gradient;
mod media;
mod overrides;
mod text;
mod values;

pub(super) use self::animate::add_menu_items;

use std::sync::Arc;

use egui::{Context, Pos2, Rect, RichText, ScrollArea, Ui};
use moshionly_core::{Document, Edit, NodeId};
use serde_json::json;

use crate::{
    commands::{CommandId, CommandRegistry},
    editor::{
        Editor,
        describe::{display_name, type_label},
        inspect::{Inspected, Shared, set_all},
    },
    theme::{Theme, icons},
    widgets::{
        ColorResponse, FontSamples, NumericField, NumericResponse, Segment, WhenNarrow, divider,
        empty_state, padded, section_header, segmented_segments_with,
    },
};

/// The two faces of the inspector. They are also the editing mode: the
/// canvas and the timeline behave by the one last chosen, even while the
/// right panel shows Vibe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InspectorTab {
    /// How the selected layer looks at rest.
    #[default]
    Design,
    /// What the selected layer does over time.
    Animate,
}

/// The three tabs of the right panel: the inspector's two faces and the
/// chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PanelTab {
    /// The inspector's Design tab.
    Design,
    /// The inspector's Animate tab.
    Animate,
    /// The chat.
    Vibe,
}

impl PanelTab {
    /// The tab showing when the inspector is on `tab`, or Vibe when the
    /// chat shows (`vibe`).
    pub(super) fn of(tab: InspectorTab, vibe: bool) -> Self {
        match (vibe, tab) {
            (true, _) => Self::Vibe,
            (false, InspectorTab::Design) => Self::Design,
            (false, InspectorTab::Animate) => Self::Animate,
        }
    }

    /// The inspector tab this is, or `None` for Vibe.
    pub(super) fn editing(self) -> Option<InspectorTab> {
        match self {
            Self::Design => Some(InspectorTab::Design),
            Self::Animate => Some(InspectorTab::Animate),
            Self::Vibe => None,
        }
    }
}

/// What the inspector remembers: the tab, which sections are open and the
/// field being edited.
#[derive(Clone, Debug)]
pub struct InspectorState {
    /// The tab showing.
    pub tab: InspectorTab,
    /// Changing the width changes the height in proportion, and back.
    pub keep_proportions: bool,
    open: Sections,
    /// A field's change is being recorded as one undo step, for the
    /// layers selected when it began.
    editing: Option<Vec<moshionly_core::NodeId>>,
    /// The document when that change began: each of its steps is worked
    /// out from there, such as which instances follow a resized main.
    began: Option<Arc<Document>>,
    /// The font families the renderer can draw, looked up once.
    families: Vec<moshionly_render::FontFamily>,
    /// The pictures of font names the font picker shows.
    samples: FontSamples,
    /// Fonts chosen lately, the latest first.
    recent_fonts: Vec<String>,
    /// The font picker is showing a family on the text among these layers,
    /// as an undo step that is still open: Enter or a click closes it as
    /// one step, Escape puts the layers back. They are the layers that
    /// were selected, text or not, so that the selection can be compared
    /// with them as it is.
    font_preview: Option<Vec<NodeId>>,
    /// Where the font picker was drawn the last time it was.
    font_picker: Option<PickerSeen>,
    /// Milliseconds between actions added to several layers at once, and
    /// between actions spaced out one after another.
    stagger: f64,
    /// An easing was the last thing copied, so "Paste easing" has one to
    /// paste.
    easing_copied: bool,
}

impl InspectorState {
    /// Tells the inspector whether an easing is on the clipboard.
    pub fn set_easing_copied(&mut self, copied: bool) {
        self.easing_copied = copied;
    }

    /// Whether the Fill section is open: the canvas shows the handles of a
    /// gradient while it is.
    pub fn fill_open(&self) -> bool {
        self.open.fill
    }

    /// Opens or closes the Fill section.
    pub fn set_fill_open(&mut self, open: bool) {
        self.open.fill = open;
    }

    /// Milliseconds between actions spaced out one after another.
    pub fn stagger(&self) -> f64 {
        self.stagger
    }

    /// The pictures of font names, for other font pickers to share.
    pub fn samples_mut(&mut self) -> &mut FontSamples {
        &mut self.samples
    }

    /// Sets the fonts chosen lately, the latest first.
    pub fn set_recent_fonts(&mut self, recent: Vec<String>) {
        self.recent_fonts = recent;
    }

    /// The fonts chosen lately, the latest first.
    pub fn recent_fonts(&self) -> &[String] {
        &self.recent_fonts
    }

    /// The families the font picker lists, instead of the ones the renderer
    /// can draw: for a window that lists fonts another way, and for tests.
    pub fn set_families(&mut self, families: Vec<moshionly_render::FontFamily>) {
        self.families = families;
    }

    /// The families `fonts` can draw, looked up the first time and kept.
    pub fn families(
        &mut self,
        fonts: &moshionly_render::FontLibrary,
    ) -> &[moshionly_render::FontFamily] {
        if self.families.is_empty() {
            self.families = fonts.families();
        }
        &self.families
    }

    /// Whether a font picker holds an undo step open to show a family.
    pub fn is_previewing_font(&self) -> bool {
        self.font_preview.is_some()
    }
}

impl Default for InspectorState {
    fn default() -> Self {
        Self {
            tab: InspectorTab::default(),
            keep_proportions: false,
            open: Sections::default(),
            editing: None,
            began: None,
            families: Vec::new(),
            samples: FontSamples::new(),
            recent_fonts: Vec::new(),
            font_preview: None,
            font_picker: None,
            stagger: 100.0,
            easing_copied: false,
        }
    }
}

/// Where the font picker was last drawn, and in which frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PickerSeen {
    /// The frame it was drawn in.
    frame: u64,
    /// Its field.
    field: Rect,
    /// Its panel, while it was open.
    panel: Option<Rect>,
}

/// Whether, and why, a font the picker shows is no longer the picker's to
/// show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    /// The picker is still there.
    No,
    /// It was not drawn in the frame before: the tab or the section that
    /// holds it went away, and with them the click-away that would have
    /// told it to put things back.
    Vanished,
    /// The pointer was pressed somewhere else, such as on the canvas, where
    /// it may begin an undo step of its own.
    PressedElsewhere,
}

impl Left {
    /// Whether the picker, as last drawn (`seen`), is gone at `frame`, with
    /// the pointer pressed at `press` in it, if it was.
    fn of(seen: Option<PickerSeen>, frame: u64, press: Option<Pos2>) -> Self {
        let Some(seen) = seen.filter(|seen| seen.frame + 1 >= frame) else {
            return Self::Vanished;
        };
        let inside = |at: Pos2| {
            seen.field.contains(at) || seen.panel.is_some_and(|panel| panel.contains(at))
        };
        match press {
            Some(at) if !inside(at) => Self::PressedElsewhere,
            _ => Self::No,
        }
    }
}

/// Which sections of the inspector are open.
#[derive(Clone, Copy, Debug)]
struct Sections {
    component: bool,
    artboard: bool,
    layout: bool,
    frame: bool,
    appearance: bool,
    fill: bool,
    stroke: bool,
    effects: bool,
    text: bool,
    image: bool,
    media: bool,
    shape: bool,
    actions: bool,
    easing: bool,
    values: bool,
    settings: bool,
}

impl Default for Sections {
    fn default() -> Self {
        Self {
            component: true,
            artboard: true,
            layout: true,
            frame: true,
            appearance: true,
            fill: true,
            stroke: true,
            effects: true,
            text: true,
            image: true,
            media: true,
            shape: true,
            actions: true,
            easing: true,
            values: true,
            settings: true,
        }
    }
}

/// What happened in the inspector.
#[derive(Debug, Default)]
pub(super) struct InspectorOutput {
    /// An edit was refused: why, in a few words.
    pub error: Option<String>,
    /// Something to know about an edit that was made, such as a clip that
    /// stops where its file ends.
    pub info: Option<String>,
    /// The person asked to choose another image for the selected images.
    pub replace_image: bool,
    /// The person asked to choose another file for these video layers or
    /// sounds.
    pub replace_media: Option<Vec<moshionly_core::NodeId>>,
    /// Commands asked for with the inspector's buttons, such as going to
    /// the main component of the selected instance.
    pub commands: Vec<crate::commands::CommandId>,
    /// A font family was picked: the window remembers it among the recent
    /// ones.
    pub chose_font: Option<String>,
}

/// The inspector's view of the editor for one frame.
pub(super) struct Bind<'a> {
    editor: &'a mut Editor,
    state: &'a mut InspectorState,
    out: &'a mut InspectorOutput,
    /// Which commands can run, for the buttons that ask for one.
    commands: &'a CommandRegistry,
    /// What the copy of a component gone into changes on the selected
    /// layers, for the dots that mark it; empty outside a copy.
    marks: overrides::Marks,
}

impl Bind<'_> {
    /// Applies a change that may come in many steps (scrubbing a field,
    /// dragging in a colour picker). The first change opens an undo step
    /// that the end of the edit closes.
    fn continuous(
        &mut self,
        changed: bool,
        finished: bool,
        summary: &str,
        edits: impl FnOnce() -> Vec<Edit>,
    ) {
        if changed {
            if self.state.editing.is_none() {
                self.editor.begin_gesture(summary);
                self.state.editing = Some(self.editor.selection.ids().to_vec());
                self.state.began = Some(Arc::clone(self.editor.document()));
            }
            self.apply(summary, &edits());
        }
        if finished && self.state.editing.take().is_some() {
            self.state.began = None;
            self.editor.commit_gesture();
        }
    }

    /// The document as it was when the change being recorded began, or
    /// as it is when none is.
    fn began(&self) -> Arc<Document> {
        Arc::clone(self.state.began.as_ref().unwrap_or(self.editor.document()))
    }

    /// Applies what a numeric field did, as one undo step.
    fn field(
        &mut self,
        response: &NumericResponse,
        summary: &str,
        edits: impl FnOnce() -> Vec<Edit>,
    ) {
        self.continuous(
            response.response.changed(),
            response.finished,
            summary,
            edits,
        );
    }

    /// Applies what a colour field did, as one undo step.
    fn color(
        &mut self,
        response: &ColorResponse,
        summary: &str,
        edits: impl FnOnce() -> Vec<Edit>,
    ) {
        self.continuous(response.changed, response.finished, summary, edits);
    }

    /// Shows `family` on the layers while the arrow keys move through the
    /// font picker. The first time opens an undo step that the choice
    /// closes ([`choose_font`](Self::choose_font)) or that is given up
    /// ([`cancel_font_preview`](Self::cancel_font_preview)); nothing is
    /// recorded in between.
    fn preview_font(&mut self, ids: &[NodeId], family: &str) {
        if self.state.font_preview.is_none() {
            // An edit begun in a field ends here, as its own step.
            finish_edit(self.state, self.editor);
            self.editor.begin_gesture("Change font");
            // The whole selection, not just the text in it (`ids`): that is
            // what `end_stale_edit` compares with the selection later.
            self.state.font_preview = Some(self.editor.selection.ids().to_vec());
        }
        self.apply(
            "Change font",
            &set_all(ids, "font", json!({ "family": family })),
        );
    }

    /// Sets `family` on the layers as one undo step: the one a preview
    /// opened, or a new one.
    fn choose_font(&mut self, ids: &[NodeId], family: &str) {
        let previewing = self.state.font_preview.take().is_some() && self.editor.in_gesture();
        self.apply(
            "Change font",
            &set_all(ids, "font", json!({ "family": family })),
        );
        if previewing {
            self.editor.commit_gesture();
        }
        self.out.chose_font = Some(family.to_owned());
    }

    /// Puts the layers back as they were before the font picker showed
    /// other families on them.
    fn cancel_font_preview(&mut self) {
        give_up_font_preview(self.state, self.editor);
    }

    /// Applies edits as one undo step, keeping the reason when they are
    /// refused.
    fn apply(&mut self, summary: &str, edits: &[Edit]) {
        if edits.is_empty() {
            return;
        }
        if let Err(error) = self.editor.apply_in_copy(summary, edits) {
            self.out.error = Some(error.problem.message);
        }
    }
}

/// Shows a numeric field for a value shared by the selection, set up by
/// `configure`. Returns what it did and the value it holds now.
fn numeric(
    ui: &mut Ui,
    value: &Shared<f64>,
    name: &str,
    configure: impl FnOnce(NumericField<'_>) -> NumericField<'_>,
) -> (NumericResponse, f64) {
    let mut number = *value.value();
    let field = NumericField::new(&mut number, name)
        .mixed(value.is_mixed())
        .id_salt(name);
    let response = configure(field).show(ui);
    (response, number)
}

/// Lets go of an edit the inspector began that can no longer finish
/// properly, so that later changes are not recorded into it: when
/// something else closed its undo step (an undo, or the canvas starting a
/// gesture of its own, which `canvas_gesture` says), or the selection
/// changed under it (the field that began it now edits other layers, or is
/// gone), in which case its step is closed here.
fn end_stale_edit(state: &mut InspectorState, editor: &mut Editor, canvas_gesture: bool) {
    if let Some(previewed) = &state.font_preview {
        if !editor.in_gesture() || canvas_gesture {
            // Something else closed the picker's step.
            state.font_preview = None;
        } else if previewed.as_slice() != editor.selection.ids() {
            // Other layers are selected: the family shown on the old ones
            // was only a preview.
            give_up_font_preview(state, editor);
        }
    }
    let Some(began) = &state.editing else {
        return;
    };
    if !editor.in_gesture() || canvas_gesture {
        state.editing = None;
        state.began = None;
    } else if began.as_slice() != editor.selection.ids() {
        state.editing = None;
        state.began = None;
        editor.commit_gesture();
    }
}

/// Ends the edit the inspector began and was never told the end of, as
/// one undo step: an arrow-key step in a field, a scrub or a colour drag
/// still held. Called as the inspector goes out of view, so that the step
/// does not stay open under the chat.
pub(super) fn finish_edit(state: &mut InspectorState, editor: &mut Editor) {
    give_up_font_preview(state, editor);
    if state.editing.take().is_some() {
        state.began = None;
        if editor.in_gesture() {
            editor.commit_gesture();
        }
    }
}

/// Puts a font the picker shows back when the picker is no longer there to
/// ask for it, before the frame does anything else to the document. Called
/// at the start of every frame, whichever tab shows.
///
/// A picker closes itself and puts things back when the person clicks away
/// or presses Escape, but only while it is drawn. It is not drawn once its
/// tab is left or its section folded, and a drag that begins on the canvas
/// would close the picker's undo step as a permanent one before the click
/// could reach it. So a pointer pressed away from the picker closes it, and
/// puts the font back, at once, and so does a picker that was not drawn in
/// the frame before.
pub(super) fn watch_font_preview(state: &mut InspectorState, editor: &mut Editor, ctx: &Context) {
    if state.font_preview.is_none() {
        return;
    }
    let press = ctx.input(|input| {
        input
            .pointer
            .any_pressed()
            .then(|| input.pointer.press_origin())
            .flatten()
    });
    let left = Left::of(state.font_picker, ctx.cumulative_frame_nr(), press);
    if left != Left::No {
        give_up_font_preview(state, editor);
    }
    if left == Left::PressedElsewhere {
        // The panel goes with it; the press itself goes on to what it hit.
        egui::Popup::close_all(ctx);
    }
}

/// Puts the layers back as they were before the font picker began showing
/// families on them, when it did.
fn give_up_font_preview(state: &mut InspectorState, editor: &mut Editor) {
    if state.font_preview.take().is_some() && editor.in_gesture() {
        // Nothing to say if the step was already gone: the layers are as
        // they were either way.
        let _ = editor.cancel_gesture();
    }
}

/// The tabs of the strip across the top of the right panel, each with its
/// icon, its tooltip and, for Vibe, the key (`vibe_key`) that shows it.
fn tab_segments(vibe_key: &str) -> [Segment<'_, PanelTab>; 3] {
    [
        Segment::new(PanelTab::Design, "Design")
            .icon(icons::PALETTE)
            .tooltip("How layers look"),
        Segment::new(PanelTab::Animate, "Animate")
            .icon(icons::WAVE_SINE)
            .tooltip("How layers move"),
        Segment::new(PanelTab::Vibe, "Vibe")
            .icon(icons::CHAT_TEARDROP_TEXT)
            .tooltip("Ask the AI for changes")
            .shortcut(vibe_key),
    ]
}

/// Draws the strip of tabs across the top of the right panel, whichever of
/// them shows, and returns the tab the person chose, if it is not `shown`.
///
/// Each tab has an icon and its name. In a panel too narrow for every name,
/// the tab showing keeps its icon and its name and the others show their
/// icons alone, with their names in their tooltips (and, for Vibe, its key).
/// In a panel too narrow even for that, which only a very small window
/// makes, every tab shows its icon alone: text is never cut off.
pub(super) fn tab_strip(ui: &mut Ui, shown: PanelTab) -> Option<PanelTab> {
    let theme = Theme::of(ui);
    let mut chosen = shown;
    let chat_key = CommandId::ToggleChat.shortcut_label().unwrap_or_default();
    ui.add_space(theme.space.md);
    padded(ui, |ui| {
        segmented_segments_with(
            ui,
            &mut chosen,
            &tab_segments(&chat_key),
            false,
            WhenNarrow::KeepChosenLabel,
        );
    });
    ui.add_space(theme.space.md);
    divider(ui);
    (chosen != shown).then_some(chosen)
}

/// Draws the inspector for the selection, under the tab strip.
/// `canvas_gesture` says that the canvas holds an undo step open (a drag,
/// or text being added); `commands` is which commands can run.
pub(super) fn inspector(
    ui: &mut Ui,
    state: &mut InspectorState,
    editor: &mut Editor,
    commands: &CommandRegistry,
    canvas_gesture: bool,
) -> InspectorOutput {
    let theme = Theme::of(ui);
    let mut out = InspectorOutput::default();
    end_stale_edit(state, editor, canvas_gesture);

    let document = Arc::clone(editor.document());
    let ids = editor.selection.ids().to_vec();
    // Inside a copy of a component, the layers are the main's with what the
    // copy changes on them laid over.
    let inside = editor.inside_copy();
    let first = match &inside {
        Some(inside) => inside.layers.first(),
        None => ids.first().and_then(|id| document.get(id)),
    };
    let Some(first) = first else {
        // Sound belongs to no layer: selected on its own, it shows here.
        let sound_only = state.tab == InspectorTab::Animate
            && !editor.actions().is_empty()
            && editor.actions().iter().all(|id| {
                document
                    .get(id)
                    .is_some_and(|node| node.node_type() == moshionly_core::NodeType::Audio)
            });
        if sound_only {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let mut bind = Bind {
                        editor,
                        state,
                        out: &mut out,
                        commands,
                        marks: overrides::Marks::default(),
                    };
                    media::sound_only(ui, &mut bind);
                    divider(ui);
                    ui.add_space(theme.space.xl);
                });
            return out;
        }
        empty_state(
            ui,
            icons::CURSOR,
            "Nothing selected",
            "Select a layer on the canvas or in the list to edit it.",
            None,
        );
        return out;
    };
    let title = if ids.len() == 1 {
        display_name(first)
    } else {
        format!("{} layers", ids.len())
    };
    section_header(ui, &title, None, |ui| {
        if ids.len() == 1 {
            ui.label(
                RichText::new(type_label(first.node_type()))
                    .font(theme.small())
                    .color(theme.color.text_tertiary),
            );
        }
    });

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut bind = Bind {
                editor,
                state,
                out: &mut out,
                commands,
                marks: inside
                    .as_ref()
                    .map(overrides::Marks::of)
                    .unwrap_or_default(),
            };
            let inspected = match &inside {
                Some(inside) => Inspected::of(&inside.layers),
                None => Inspected::new(&document, &ids),
            };
            match (bind.state.tab, &inside) {
                (InspectorTab::Design, Some(inside)) => {
                    overrides::banner(ui, &mut bind, inside);
                    overrides::design_tab(ui, &mut bind, &inspected);
                }
                (InspectorTab::Design, None) => design::design_tab(ui, &mut bind, &inspected),
                (InspectorTab::Animate, Some(inside)) => {
                    overrides::animate_tab(ui, &mut bind, inside);
                }
                (InspectorTab::Animate, None) => animate::animate_tab(ui, &mut bind, &inspected),
            }
            divider(ui);
            ui.add_space(theme.space.xl);
        });
    out
}

#[cfg(test)]
mod tests {
    use egui::Color32;
    use moshionly_core::NodeId;

    use super::*;
    use crate::{
        editor::view::tests::editor, shell::layout::PanelSizes, widgets::width_for_all_labels,
    };

    /// What the chat's message box, model button and starter cards were
    /// drawn for: the default width is never less than this.
    const CHAT_COMFORTABLE_WIDTH: f32 = 320.0;

    /// The screen densities the app runs at, from a plain screen to the
    /// densest laptop and monitor screens. Text is laid out on the grid of
    /// the screen's pixels, so it is not the same width at each.
    const DENSITIES: [f32; 6] = [1.0, 1.25, 1.5, 2.0, 2.5, 3.0];

    /// Runs `body` in a frame of a window at `density` pixels per point
    /// that has the app's fonts and theme, and returns what it makes.
    fn measured<R>(density: f32, body: impl Fn(&mut Ui) -> R) -> R {
        let made = std::cell::RefCell::new(None);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(400.0, 100.0))
            .with_pixels_per_point(density)
            .with_context_setup(crate::theme::install)
            .build_ui(|ui| *made.borrow_mut() = Some(body(ui)));
        harness.run();
        drop(harness);
        made.into_inner().expect("the frame ran")
    }

    /// What the right panel's tab strip needs at `density`, at the app's
    /// font: the width of the control that shows every icon and name, one
    /// more average letter in every cell, and the padding either side of
    /// the strip. Returns the strip's own width and the whole panel's.
    fn tab_strip_needs_at(density: f32) -> (f32, f32) {
        measured(density, |ui| {
            let theme = Theme::of(ui);
            let segments = tab_segments("⌘J");
            let strip = width_for_all_labels(ui, &segments);
            let names: String = segments.iter().map(|segment| segment.label).collect();
            let letters = names.chars().count() as f32;
            let width = ui
                .painter()
                .layout_no_wrap(names, theme.body_medium(), Color32::PLACEHOLDER)
                .size()
                .x;
            let spare = segments.len() as f32 * width / letters;
            (strip, strip + spare + 2.0 * theme.space.xl)
        })
    }

    /// The most the strip and the panel need at any of the [`DENSITIES`].
    fn tab_strip_needs() -> (f32, f32) {
        DENSITIES
            .map(tab_strip_needs_at)
            .into_iter()
            .fold((0.0, 0.0), |(strip, panel), (s, p)| {
                (strip.max(s), panel.max(p))
            })
    }

    #[test]
    fn the_default_width_shows_every_tab_with_icon_and_name_and_room_to_spare() {
        let (strip, needed) = tab_strip_needs();
        let default = PanelSizes::default().right;
        eprintln!("most: strip {strip:.1}, with spare and padding {needed:.1}, default {default}");
        assert!(
            default >= needed,
            "the default right panel is {default} wide, and its tab strip needs {needed}: \
             a label or the font got wider; raise `right_panel` in the theme's sizes"
        );
        // The chat is comfortable at it too, and it can still be dragged.
        assert!(default >= CHAT_COMFORTABLE_WIDTH);
        assert!(default <= Theme::light().size.panel_max);
    }

    #[test]
    fn at_the_narrowest_the_tab_strip_cannot_show_every_name() {
        // So the narrow rule is what the least width shows, and the default
        // really is what gives the names room.
        let (strip, _) = tab_strip_needs();
        let size = &Theme::light().size;
        let at_the_least = size.panel_min - 2.0 * Theme::light().space.xl;
        assert!(strip > at_the_least, "{strip} fits in {at_the_least}");
    }

    fn id(text: &str) -> NodeId {
        NodeId::from(text)
    }

    #[test]
    fn an_edit_left_open_is_closed_when_the_selection_changes() {
        let mut editor = editor();
        let mut state = InspectorState::default();
        editor.selection.select(id("loose"));
        editor.begin_gesture("Change opacity");
        state.editing = Some(editor.selection.ids().to_vec());
        state.began = Some(Arc::clone(editor.document()));
        editor
            .apply("Change opacity", &[Edit::set("loose", "opacity", 50.0)])
            .unwrap();
        // The same selection: the edit goes on.
        end_stale_edit(&mut state, &mut editor, false);
        assert!(state.editing.is_some() && editor.in_gesture());
        // Another selection: the step is closed and forgotten.
        editor.selection.select(id("card"));
        end_stale_edit(&mut state, &mut editor, false);
        assert!(state.editing.is_none() && state.began.is_none());
        assert!(!editor.in_gesture());
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Change opacity"));
    }

    /// An editor with a text layer, set in Inter, selected and with Lora
    /// shown on it as the font picker's preview.
    fn previewing() -> (Editor, InspectorState) {
        let mut editor = editor();
        let mut state = InspectorState::default();
        let text = moshionly_core::build::default_layer(moshionly_core::NodeType::Text).unwrap();
        let (text_id, edits) =
            moshionly_core::build::add_layer(editor.document(), &id("ab"), text).unwrap();
        editor.apply("Add text", &edits).unwrap();
        editor.selection.select(text_id.clone());
        let mut out = InspectorOutput::default();
        Bind {
            editor: &mut editor,
            state: &mut state,
            out: &mut out,
            commands: &CommandRegistry::new(),
            marks: overrides::Marks::default(),
        }
        .preview_font(&[text_id], "Lora");
        (editor, state)
    }

    fn text_family(editor: &Editor) -> String {
        let id = editor.selection.ids()[0].clone();
        match &editor.document().get(&id).unwrap().data {
            moshionly_core::model::NodeData::Text(text) => text.font.family.clone(),
            _ => panic!("not text"),
        }
    }

    #[test]
    fn a_font_shown_by_the_picker_is_put_back_when_other_layers_are_selected() {
        let (mut editor, mut state) = previewing();
        assert_eq!(text_family(&editor), "Lora");
        assert!(state.is_previewing_font() && editor.in_gesture());
        // The same selection: the preview goes on.
        end_stale_edit(&mut state, &mut editor, false);
        assert!(state.is_previewing_font());
        // Another layer selected: what was shown on the first one is undone.
        let first = editor.selection.ids()[0].clone();
        editor.selection.select(id("card"));
        end_stale_edit(&mut state, &mut editor, false);
        assert!(!state.is_previewing_font() && !editor.in_gesture());
        editor.selection.select(first);
        assert_eq!(text_family(&editor), "Inter");
    }

    #[test]
    fn a_font_shown_by_the_picker_stays_while_the_selection_holds_other_layers_too() {
        // Text and a layer that is not text selected together: the picker
        // shows the family on the text only, and the selection is the same
        // one from frame to frame.
        let mut editor = editor();
        let mut state = InspectorState::default();
        let text = moshionly_core::build::default_layer(moshionly_core::NodeType::Text).unwrap();
        let (text_id, edits) =
            moshionly_core::build::add_layer(editor.document(), &id("ab"), text).unwrap();
        editor.apply("Add text", &edits).unwrap();
        editor.selection.set([text_id.clone(), id("loose")]);
        let mut out = InspectorOutput::default();
        Bind {
            editor: &mut editor,
            state: &mut state,
            out: &mut out,
            commands: &CommandRegistry::new(),
            marks: overrides::Marks::default(),
        }
        .preview_font(std::slice::from_ref(&text_id), "Lora");
        end_stale_edit(&mut state, &mut editor, false);
        assert!(state.is_previewing_font() && editor.in_gesture());
        assert_eq!(text_family(&editor), "Lora");
        // Selecting something else still puts it back.
        editor.selection.select(id("card"));
        end_stale_edit(&mut state, &mut editor, false);
        assert!(!state.is_previewing_font() && !editor.in_gesture());
        editor.selection.select(text_id);
        assert_eq!(text_family(&editor), "Inter");
    }

    #[test]
    fn a_picker_is_left_when_it_was_not_drawn_in_the_frame_before_or_a_press_missed_it() {
        let field = Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(200.0, 28.0));
        let panel = Rect::from_min_size(egui::pos2(100.0, 132.0), egui::vec2(200.0, 300.0));
        let seen = |frame: u64, panel: Option<Rect>| {
            Some(PickerSeen {
                frame,
                field,
                panel,
            })
        };
        let (inside_panel, inside_field, away) = (
            egui::pos2(150.0, 200.0),
            egui::pos2(150.0, 110.0),
            egui::pos2(600.0, 200.0),
        );
        // Drawn in the frame before, or in this one: it is there.
        assert_eq!(Left::of(seen(9, Some(panel)), 10, None), Left::No);
        assert_eq!(Left::of(seen(10, Some(panel)), 10, None), Left::No);
        // Not drawn since two frames ago, or never: it vanished.
        assert_eq!(Left::of(seen(8, Some(panel)), 10, None), Left::Vanished);
        assert_eq!(Left::of(None, 10, None), Left::Vanished);
        // A press on the panel or on the field is the picker's own.
        assert_eq!(
            Left::of(seen(9, Some(panel)), 10, Some(inside_panel)),
            Left::No
        );
        assert_eq!(
            Left::of(seen(9, Some(panel)), 10, Some(inside_field)),
            Left::No
        );
        // Anywhere else it is not: the canvas, say.
        assert_eq!(
            Left::of(seen(9, Some(panel)), 10, Some(away)),
            Left::PressedElsewhere
        );
        // Without a panel, only the field is the picker's.
        assert_eq!(
            Left::of(seen(9, None), 10, Some(inside_panel)),
            Left::PressedElsewhere
        );
        assert_eq!(Left::of(seen(9, None), 10, Some(inside_field)), Left::No);
        // Having vanished comes first.
        assert_eq!(
            Left::of(seen(5, Some(panel)), 10, Some(away)),
            Left::Vanished
        );
    }

    #[test]
    fn a_font_shown_by_the_picker_is_put_back_when_the_inspector_goes_out_of_view() {
        let (mut editor, mut state) = previewing();
        finish_edit(&mut state, &mut editor);
        assert!(!state.is_previewing_font() && !editor.in_gesture());
        assert_eq!(text_family(&editor), "Inter");
    }

    #[test]
    fn a_preview_whose_step_was_closed_elsewhere_is_forgotten_and_not_undone() {
        let (mut editor, mut state) = previewing();
        // Something else closed the step: an undo, or the canvas starting a
        // gesture of its own.
        editor.begin_gesture("Move");
        end_stale_edit(&mut state, &mut editor, true);
        assert!(!state.is_previewing_font());
        assert!(editor.in_gesture(), "the canvas's step stays open");
        assert_eq!(
            text_family(&editor),
            "Lora",
            "it is not undone behind its back"
        );
    }

    #[test]
    fn an_edit_closed_elsewhere_is_forgotten() {
        let mut editor = editor();
        let mut state = InspectorState::default();
        editor.selection.select(id("loose"));
        // An undo closed the step.
        state.editing = Some(editor.selection.ids().to_vec());
        state.began = Some(Arc::clone(editor.document()));
        end_stale_edit(&mut state, &mut editor, false);
        assert!(state.editing.is_none() && state.began.is_none());
        // A drag on the canvas opened a step of its own: it is left alone.
        state.editing = Some(vec![id("card")]);
        editor.begin_gesture("Move");
        end_stale_edit(&mut state, &mut editor, true);
        assert!(state.editing.is_none());
        assert!(editor.in_gesture(), "the canvas's step stays open");
    }
}
