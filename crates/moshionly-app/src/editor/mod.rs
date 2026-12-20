//! The editor's state: the open document and everything about it that is
//! not the document.
//!
//! The document lives in a [`SessionHandle`], shared with the MCP server and
//! the chat, which may change it from other threads. [`Editor`] keeps a
//! snapshot of it for the frame being drawn and the state of the window
//! around it: the selection, the layer under the pointer, the current
//! artboard, the playhead and the active tool. None of that is saved in the
//! file.
//!
//! The rules are kept apart from the window, in modules that can be tested
//! on their own:
//!
//! - [`actions`]: the actions of layers: adding, retiming, staggering and
//!   grouping them.
//! - [`assets`]: the image, video and sound files a project uses, kept
//!   with its file.
//! - [`settle`]: the box auto-sized text is drawn in, which moving,
//!   resizing and grouping work on.
//! - [`selection`]: what a click selects, groups and locks included.
//! - [`view`]: where things are on the canvas, hit testing and marquees.
//! - [`transform`]: moving, resizing and rotating, from a pointer to edits.
//! - [`drag`]: a drag of the selection as one undo step.
//! - [`motion`]: dragging in the Animate tab makes move actions, and the
//!   paths layers travel.
//! - [`playback`]: the playhead tied to a clock while playing.
//! - [`create`], [`pen`], [`line`] and [`text`]: making layers with the
//!   tools, straight lines and arrows, and typing text on the canvas.
//! - [`points`] and [`path_ops`]: editing the points of a path layer, and
//!   the operations on a path's anchors that it uses.
//! - [`convert`]: Convert to path, turning rectangles, ellipses, stars and
//!   text into paths.
//! - [`media`]: bringing video and sound files in as video layers and
//!   audio items.
//! - [`svg`]: placing an imported SVG on an artboard as one group.
//! - [`clipboard`]: copying and pasting layers, actions and easing as
//!   Moshionly's JSON.
//! - [`components`]: main components, where new instances of them go, what
//!   deleting a main does to its instances, and going into a copy to change
//!   a layer of its main in that copy only (overrides).
//! - [`overrides`]: what a copy of a component changes on its main's
//!   layers, as the inspector reads it, and taking those changes off.
//! - [`snap`]: snapping to edges and centres, with guides.
//! - [`guides`]: the guide lines pulled out of the rulers: making, moving
//!   and removing them.
//! - [`tree`]: the rows of the layer list.
//! - [`timeline`]: the timeline's rows, from an artboard's animations.
//! - [`clips`]: video and sound clips on the timeline: moving and
//!   trimming them.
//! - [`describe`]: the names nodes are shown with.
//! - [`inspect`]: reading properties across a selection, mixed or not.
//! - [`effects`]: a layer's shadow, blur, glow, grain and directional
//!   blur, added, changed and removed layer by layer.
//! - [`fonts`]: the fonts the text uses, the ones this computer lacks, and
//!   replacing fonts across the project.
//! - [`gradient`]: a gradient's stops, direction and handles.

pub mod actions;
pub mod assets;
pub mod clipboard;
pub mod clips;
pub mod components;
pub mod convert;
pub mod create;
pub mod describe;
pub mod drag;
pub mod effects;
pub mod fonts;
pub mod gradient;
pub mod guides;
pub mod inspect;
pub mod line;
pub mod media;
pub mod motion;
pub mod overrides;
pub mod path_ops;
pub mod pen;
pub mod playback;
pub mod points;
pub mod selection;
pub mod settle;
pub mod snap;
pub mod svg;
pub mod text;
pub mod timeline;
pub mod transform;
pub mod tree;
pub mod view;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use moshionly_agent::{Origin, SessionHandle, Step, Subscription};
use moshionly_core::eval::evaluate_opened;
use moshionly_core::{Document, Edit, EditError, NodeId, Scene, evaluate, evaluate_at_rest};
use moshionly_render::Renderer;

pub use self::selection::{Pick, Picked, Selection};
use crate::shell::Tool;

/// Wakes the window when the document changes from elsewhere.
#[derive(Default)]
struct Notifier {
    /// Set by every change, cleared when the editor has caught up.
    changed: AtomicBool,
    /// The window to repaint, once there is one.
    ctx: Mutex<Option<egui::Context>>,
}

impl Notifier {
    fn notify(&self) {
        self.changed.store(true, Ordering::Release);
        let ctx = self.ctx.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(ctx) = ctx.as_ref() {
            ctx.request_repaint();
        }
    }
}

/// A scene kept for hit testing and selection boxes, with what it was
/// evaluated for.
struct CachedScene {
    version: u64,
    time: Option<f64>,
    /// The copy of a component whose layers the scene tells apart.
    opened: Option<NodeId>,
    scene: Option<Arc<Scene>>,
}

/// The open document and the editor's state around it.
pub struct Editor {
    session: SessionHandle,
    notifier: Arc<Notifier>,
    _subscription: Subscription,
    /// The document as of the last [`sync`](Self::sync).
    document: Arc<Document>,
    /// The session's revision that `document` is.
    revision: u64,
    /// What is selected.
    pub selection: Selection,
    /// The selected actions, in the order they were selected.
    actions: Vec<NodeId>,
    /// The layer the pointer is over, as a click would pick it.
    pub hover: Option<NodeId>,
    /// The artboard being worked on: the timeline shows it and new layers
    /// go into it.
    artboard: Option<NodeId>,
    /// The current time, in milliseconds.
    playhead: f64,
    /// Whether the canvas shows the playhead's moment (the Animate tab)
    /// rather than the design at rest (the Design tab).
    animating: bool,
    /// The active tool.
    pub tool: Tool,
    /// The path layer whose points are being edited, and which are selected.
    points: Option<points::PointEdit>,
    /// Whether guides are showing. Hidden guides are not snapped to. On
    /// unless the window turns it off.
    pub guides_shown: bool,
    /// Draws, hit-tests and measures. Shared with the canvas workers.
    renderer: Renderer,
    scenes: HashMap<NodeId, CachedScene>,
    /// Scenes at rest, for measuring text while the canvas shows another
    /// moment, with the artboard version each is for.
    rest_scenes: HashMap<NodeId, (u64, Option<Arc<Scene>>)>,
    /// For each artboard, the revision at which its content last changed.
    versions: HashMap<NodeId, u64>,
    /// The document as a drag found it, once text was settled: a drag
    /// that leaves it so makes no undo step.
    drag_start: Option<Arc<Document>>,
    /// The project file images are found next to.
    project: Option<PathBuf>,
    /// The project file changed since [`take_project_change`](Self::take_project_change)
    /// was last asked.
    project_changed: bool,
    /// How long the video and sound files clips play are.
    lengths: clips::FileLengths,
    /// The fonts the text uses, with the revision they were read at.
    fonts_used: Option<(u64, Arc<Vec<fonts::FontUse>>)>,
}

impl Editor {
    /// An editor on `session`, measuring and hit-testing with `renderer`.
    pub fn new(session: SessionHandle, renderer: Renderer) -> Self {
        let notifier = Arc::new(Notifier::default());
        let listener = Arc::clone(&notifier);
        let subscription = session.subscribe(move |_| listener.notify());
        let (document, revision) = session.read(|s| (s.snapshot(), s.revision()));
        let project = session.path();
        renderer.assets().set_project_file(project.clone());
        let mut editor = Self {
            session,
            notifier,
            _subscription: subscription,
            document,
            revision,
            selection: Selection::new(),
            actions: Vec::new(),
            hover: None,
            artboard: None,
            playhead: 0.0,
            animating: false,
            tool: Tool::default(),
            points: None,
            guides_shown: true,
            renderer,
            scenes: HashMap::new(),
            rest_scenes: HashMap::new(),
            versions: HashMap::new(),
            drag_start: None,
            project,
            project_changed: false,
            lengths: clips::FileLengths::default(),
            fonts_used: None,
        };
        editor.artboard = editor.document.artboards().first().cloned();
        editor
    }

    /// The fonts the text of the open document uses (see [`fonts`]),
    /// worked out again only when the document has changed.
    pub fn fonts_used(&mut self) -> Arc<Vec<fonts::FontUse>> {
        let revision = self.revision;
        match &self.fonts_used {
            Some((at, used)) if *at == revision => Arc::clone(used),
            _ => {
                let used = Arc::new(fonts::fonts_used(&self.document));
                self.fonts_used = Some((revision, Arc::clone(&used)));
                used
            }
        }
    }

    /// The shared session the document lives in.
    pub fn session(&self) -> &SessionHandle {
        &self.session
    }

    /// The renderer used for hit testing and measuring text.
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// Tells the editor which window to repaint when the document changes
    /// from another thread. Cheap; call it every frame.
    pub fn attach(&self, ctx: &egui::Context) {
        let mut slot = self
            .notifier
            .ctx
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(ctx.clone());
        }
    }

    /// The document as of the last [`sync`](Self::sync).
    pub fn document(&self) -> &Arc<Document> {
        &self.document
    }

    /// The session's revision the document snapshot is at.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The revision at which the content of `artboard` last changed: what
    /// its picture depends on.
    pub fn artboard_version(&self, artboard: &NodeId) -> u64 {
        self.versions
            .get(artboard)
            .copied()
            .unwrap_or(self.revision)
    }

    /// Catches up with the session: takes the newest document and lets go
    /// of selected and hovered nodes that no longer exist. Returns whether
    /// the document, or the file it is saved as, changed.
    pub fn sync(&mut self) -> bool {
        self.notifier.changed.store(false, Ordering::Release);
        let (revision, document, path) = self
            .session
            .read(|s| (s.revision(), s.snapshot(), s.path().map(ToOwned::to_owned)));
        // Saving as another file changes where relative image paths are
        // found without changing the document.
        let moved = self.project != path;
        if moved {
            self.renderer.assets().set_project_file(path.clone());
            self.project = path;
            self.project_changed = true;
        }
        if revision == self.revision {
            return moved;
        }
        let previous = std::mem::replace(&mut self.document, document);
        self.revision = revision;
        // Artboards whose content did not change keep their version, so
        // their pictures are not drawn again. Instances count as content:
        // a change to a component they show changes them too.
        let mut versions = HashMap::new();
        let mut components = HashMap::new();
        for artboard in self.document.artboards() {
            let version = match self.versions.get(artboard) {
                Some(version)
                    if same_artboard(&previous, &self.document, artboard)
                        && same_shown_components(
                            &previous,
                            &self.document,
                            artboard,
                            &mut components,
                        ) =>
                {
                    *version
                }
                _ => revision,
            };
            versions.insert(artboard.clone(), version);
        }
        self.versions = versions;
        self.selection.retain_existing(&self.document);
        self.check_point_edit();
        let document = Arc::clone(&self.document);
        self.actions
            .retain(|id| document.get(id).is_some_and(|node| node.is_animation()));
        if self
            .hover
            .as_ref()
            .is_some_and(|id| !self.document.contains(id))
        {
            self.hover = None;
        }
        if self
            .artboard
            .as_ref()
            .is_none_or(|id| !self.document.contains(id))
        {
            self.artboard = self.document.artboards().first().cloned();
        }
        self.scenes
            .retain(|artboard, _| self.document.contains(artboard));
        self.rest_scenes
            .retain(|artboard, _| self.document.contains(artboard));
        true
    }

    /// The project file the document is saved as, which relative image
    /// paths are found next to. `None` for a project never saved.
    pub fn project_file(&self) -> Option<&std::path::Path> {
        self.project.as_deref()
    }

    /// Whether the project file changed (opened, saved as another file)
    /// since the last time this was asked: pictures with images in them
    /// need drawing again.
    pub fn take_project_change(&mut self) -> bool {
        std::mem::take(&mut self.project_changed)
    }

    /// Whether something changed the document since the last sync, for
    /// example an agent on another thread.
    pub fn is_behind(&self) -> bool {
        self.notifier.changed.load(Ordering::Acquire)
    }

    /// Applies a batch of edits as one undo step made by the person, and
    /// catches up. Returns whether anything changed.
    ///
    /// The edits are made as they are, also while a copy of a component is
    /// gone into (see [`Selection::inside`]): a change to a layer of the
    /// main changes the main. What is meant for the copy only goes through
    /// [`apply_in_copy`](Self::apply_in_copy).
    pub fn apply(&mut self, summary: &str, edits: &[Edit]) -> Result<bool, EditError> {
        if edits.is_empty() {
            return Ok(false);
        }
        let changed = self.session.apply(Origin::User, summary, edits)?;
        self.sync();
        Ok(changed)
    }

    /// [`apply`](Self::apply) for what the person changes on the layers
    /// they have selected: the Design panel's fields, and Replace image.
    ///
    /// While a copy of a component is gone into (see
    /// [`Selection::inside`]), changes to the layers of its main are made
    /// to that copy only: they become its overrides (see
    /// [`through_copy`](Self::through_copy)). With no copy gone into it is
    /// `apply`.
    pub fn apply_in_copy(&mut self, summary: &str, edits: &[Edit]) -> Result<bool, EditError> {
        if edits.is_empty() {
            return Ok(false);
        }
        let through = self.through_copy(summary, edits)?;
        self.apply(summary, through.as_ref())
    }

    /// `edits`, with the changes to layers inside the main component of
    /// the copy being gone into made changes of that copy's overrides
    /// instead. Edits that do not touch those layers are as they were.
    /// Adding or removing a layer of the main there is refused: that is
    /// not something one copy can do.
    fn through_copy<'a>(
        &self,
        summary: &str,
        edits: &'a [Edit],
    ) -> Result<std::borrow::Cow<'a, [Edit]>, EditError> {
        use moshionly_core::ProblemKind;
        let Some(instance) = self.selection.inside() else {
            return Ok(std::borrow::Cow::Borrowed(edits));
        };
        let Some(main) = self
            .document
            .get(instance)
            .and_then(|node| node.component())
        else {
            return Ok(std::borrow::Cow::Borrowed(edits));
        };
        let in_main = |id: &NodeId| id != main && self.document.is_ancestor(main, id);
        let refused = |index: usize, message: String| EditError {
            index,
            total: edits.len(),
            summary: summary.to_owned(),
            problem: moshionly_core::Problem {
                kind: ProblemKind::Component,
                node: Some(instance.clone()),
                field: None,
                message,
            },
        };
        for (index, edit) in edits.iter().enumerate() {
            let inside = match edit {
                Edit::Update { .. } => false,
                Edit::Remove { id } => in_main(id),
                Edit::Add { node } => node
                    .parent
                    .as_ref()
                    .is_some_and(|parent| parent == main || in_main(parent)),
            };
            if inside {
                return Err(refused(
                    index,
                    "A layer inside a copy of a component cannot be added or removed there: that \
                     changes the main component. Go to the main component to do it."
                        .to_owned(),
                ));
            }
        }
        let touches = edits
            .iter()
            .any(|edit| matches!(edit, Edit::Update { id, .. } if in_main(id)));
        if !touches {
            return Ok(std::borrow::Cow::Borrowed(edits));
        }
        moshionly_core::build::through_instance(&self.document, instance, edits)
            .map(std::borrow::Cow::Owned)
            .map_err(|error| refused(0, error.to_string()))
    }

    /// Opens a gesture: everything applied until
    /// [`commit_gesture`](Self::commit_gesture) is one undo step.
    pub fn begin_gesture(&mut self, summary: &str) {
        self.session
            .write(|s| s.begin_gesture(Origin::User, summary));
    }

    /// Whether a gesture is open.
    pub fn in_gesture(&self) -> bool {
        self.session.read(|s| s.in_gesture())
    }

    /// Closes the open gesture as one undo step.
    pub fn commit_gesture(&mut self) {
        self.session.write(|s| s.commit_gesture());
        self.sync();
    }

    /// Closes the open gesture and puts the document back as it was when
    /// the gesture began.
    pub fn cancel_gesture(&mut self) -> Result<(), EditError> {
        let result = self.session.write(|s| s.cancel_gesture());
        self.sync();
        result
    }

    /// Undoes the most recent step. Returns it, or `None` when there was
    /// nothing to undo.
    pub fn undo(&mut self) -> Result<Option<Step>, EditError> {
        let step = self.session.undo();
        self.sync();
        step
    }

    /// Redoes the most recently undone step.
    pub fn redo(&mut self) -> Result<Option<Step>, EditError> {
        let step = self.session.redo();
        self.sync();
        step
    }

    /// The menu label for undo: "Undo Move", or plain "Undo" when the step
    /// has no summary. `None` when there is nothing to undo.
    pub fn undo_label(&self) -> Option<String> {
        self.session.read(|s| {
            s.can_undo()
                .then(|| step_label("Undo", s.undo_steps().last()))
        })
    }

    /// The menu label for redo, like [`undo_label`](Self::undo_label).
    pub fn redo_label(&self) -> Option<String> {
        self.session.read(|s| {
            s.can_redo()
                .then(|| step_label("Redo", s.redo_steps().last()))
        })
    }

    /// Whether the document differs from its file.
    pub fn has_unsaved_changes(&self) -> bool {
        self.session.read(|s| s.has_unsaved_changes())
    }

    /// The artboard being worked on.
    pub fn artboard(&self) -> Option<&NodeId> {
        self.artboard.as_ref()
    }

    /// Makes `artboard` the one being worked on.
    pub fn set_artboard(&mut self, artboard: Option<NodeId>) {
        if artboard
            .as_ref()
            .is_none_or(|id| self.document.contains(id))
        {
            self.artboard = artboard;
        }
    }

    /// Makes the artboard of the selection the one being worked on.
    pub fn follow_selection(&mut self) {
        let artboard = self
            .selection
            .ids()
            .first()
            .and_then(|id| self.artboard_of_shown(id))
            .map(|node| node.id.clone());
        if artboard.is_some() {
            self.artboard = artboard;
        }
    }

    /// The current time, in milliseconds.
    pub fn playhead(&self) -> f64 {
        self.playhead
    }

    /// Moves the playhead. Negative and undefined times count as 0.
    pub fn set_playhead(&mut self, time: f64) {
        self.playhead = if time.is_finite() { time.max(0.0) } else { 0.0 };
    }

    /// Whether the canvas shows the playhead's moment rather than the
    /// design at rest.
    pub fn is_animating(&self) -> bool {
        self.animating
    }

    /// Shows the playhead's moment (true) or the design at rest (false).
    pub fn set_animating(&mut self, animating: bool) {
        self.animating = animating;
    }

    /// The time the canvas shows: `None` for the design at rest.
    pub fn view_time(&self) -> Option<f64> {
        self.animating.then_some(self.playhead)
    }

    /// The scene of `artboard` as the canvas shows it now, evaluated once
    /// per revision and time. `None` when the artboard cannot be evaluated.
    ///
    /// While a copy of a component on `artboard` is gone into, the layers
    /// inside that copy have the ids [`inside_id`](moshionly_core::eval::inside_id)
    /// makes, so that they are not mistaken for the layers of the main.
    pub fn scene(&mut self, artboard: &NodeId) -> Option<Arc<Scene>> {
        let time = self.view_time();
        let version = self.artboard_version(artboard);
        let opened = self.opened_on(artboard);
        if let Some(cached) = self.scenes.get(artboard)
            && cached.version == version
            && cached.time == time
            && cached.opened == opened
        {
            return cached.scene.clone();
        }
        let fonts = self.renderer.fonts();
        let scene = match (&opened, time) {
            (Some(instance), time) => {
                evaluate_opened(&self.document, artboard, time, fonts, instance)
            }
            (None, Some(time)) => evaluate(&self.document, artboard, time, fonts),
            (None, None) => evaluate_at_rest(&self.document, artboard, fonts),
        }
        .ok()
        .map(Arc::new);
        self.scenes.insert(
            artboard.clone(),
            CachedScene {
                version,
                time,
                opened,
                scene: scene.clone(),
            },
        );
        scene
    }

    /// The copy of a component that is gone into, when it is on `artboard`.
    fn opened_on(&self, artboard: &NodeId) -> Option<NodeId> {
        let instance = self.selection.inside()?;
        (self.document.artboard_of(instance)?.id == *artboard).then(|| instance.clone())
    }

    /// The artboard `id` is shown on: a layer inside the copy being gone
    /// into is shown where the copy is, and any other layer where it is.
    pub(crate) fn artboard_of_shown(&self, id: &NodeId) -> Option<&moshionly_core::Node> {
        match self.selection.inside() {
            Some(instance) if self.selection.is_inside_layer(&self.document, id) => {
                self.document.artboard_of(instance)
            }
            _ => self.document.artboard_of(id),
        }
    }
}

/// Whether an artboard and everything in it are the same in two documents.
/// Its guides do not count: they are not drawn into its picture, so moving
/// one does not make the picture again.
fn same_artboard(a: &Document, b: &Document, artboard: &NodeId) -> bool {
    use moshionly_core::Family;
    if without_guides(a.get(artboard)) != without_guides(b.get(artboard)) {
        return false;
    }
    [Family::Layer, Family::Animation]
        .into_iter()
        .all(|family| {
            let mut left = a.walk(artboard, family);
            let mut right = b.walk(artboard, family);
            loop {
                match (left.next(), right.next()) {
                    (None, None) => return true,
                    (Some((_, x)), Some((_, y))) if x == y => {}
                    _ => return false,
                }
            }
        })
}

/// A node as it is drawn: an artboard without its guides.
fn without_guides(node: Option<&moshionly_core::Node>) -> Option<moshionly_core::Node> {
    let mut node = node.cloned()?;
    if let moshionly_core::model::NodeData::Artboard(artboard) = &mut node.data {
        artboard.guides.clear();
    }
    Some(node)
}

/// Whether every component that instances inside `root` show, directly or
/// through other components, looks the same in two documents. `known`
/// remembers the components already compared, across calls.
fn same_shown_components(
    a: &Document,
    b: &Document,
    root: &NodeId,
    known: &mut HashMap<NodeId, bool>,
) -> bool {
    let mut pending: Vec<NodeId> = b
        .walk(root, moshionly_core::Family::Layer)
        .filter_map(|(_, node)| node.component().cloned())
        .collect();
    let mut seen = HashSet::new();
    while let Some(component) = pending.pop() {
        if !seen.insert(component.clone()) {
            continue;
        }
        let same = *known
            .entry(component.clone())
            .or_insert_with(|| same_component(a, b, &component));
        if !same {
            return false;
        }
        pending.extend(
            b.walk(&component, moshionly_core::Family::Layer)
                .filter_map(|(_, node)| node.component().cloned()),
        );
    }
    true
}

/// Whether a component looks the same in two documents: the component
/// itself, the layers in it, and the animations of its artboard that
/// target those layers, in the same order.
fn same_component(a: &Document, b: &Document, component: &NodeId) -> bool {
    use moshionly_core::Family;
    let (Some(left), Some(right)) = (a.get(component), b.get(component)) else {
        return false;
    };
    if left != right {
        return false;
    }
    let (Some(home), Some(other)) = (a.artboard_of(component), b.artboard_of(component)) else {
        return false;
    };
    if home.id != other.id {
        return false;
    }
    let layers = |document: &Document| -> Vec<NodeId> {
        document
            .walk(component, Family::Layer)
            .map(|(_, node)| node.id.clone())
            .collect()
    };
    let inside = layers(b);
    if layers(a) != inside
        || !inside
            .iter()
            .all(|id| a.get(id).is_some_and(|node| b.get(id) == Some(node)))
    {
        return false;
    }
    let targets: HashSet<&NodeId> = inside.iter().collect();
    let animates_inside =
        |node: &&moshionly_core::Node| node.target().is_some_and(|target| targets.contains(target));
    let left = a.walk(&home.id, Family::Animation).map(|(_, node)| node);
    let right = b.walk(&home.id, Family::Animation).map(|(_, node)| node);
    left.filter(animates_inside)
        .eq(right.filter(animates_inside))
}

/// "Undo Move" from "Undo" and a step summarised as "Move".
fn step_label(verb: &str, step: Option<&Step>) -> String {
    match step.map(|step| step.summary.trim()) {
        Some(summary) if !summary.is_empty() => format!("{verb} {summary}"),
        _ => verb.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use moshionly_agent::Session;
    use moshionly_core::build;
    use moshionly_render::{AssetLoader, FontLibrary};

    use super::*;

    fn editor() -> Editor {
        let mut document = Document::new("Test");
        let (_, edits) = build::add_artboard(&document, "Scene 1", 1080.0, 1080.0).unwrap();
        document.apply(&edits).unwrap();
        let session = SessionHandle::new(Session::new(document));
        Editor::new(
            session,
            Renderer::new(FontLibrary::bundled(), AssetLoader::default()),
        )
    }

    #[test]
    fn edits_from_another_thread_are_picked_up() {
        let mut editor = editor();
        let artboard = editor.artboard().cloned().unwrap();
        let rect = build::default_layer(moshionly_core::NodeType::Rect).unwrap();
        let (id, edits) = build::add_layer(editor.document(), &artboard, rect).unwrap();
        editor.apply("Add rectangle", &edits).unwrap();
        editor.selection.select(id.clone());
        assert!(!editor.is_behind());

        let session = editor.session().clone();
        let remover = id.clone();
        std::thread::spawn(move || {
            session
                .apply(Origin::Agent, "Remove", &[Edit::remove(remover)])
                .unwrap();
        })
        .join()
        .unwrap();
        assert!(editor.is_behind());
        assert!(editor.document().contains(&id), "not synced yet");
        assert!(editor.sync());
        assert!(!editor.document().contains(&id));
        assert!(editor.selection.is_empty(), "the removed layer is let go");
        assert!(!editor.sync(), "nothing new");
    }

    #[test]
    fn undo_is_labelled_with_the_step() {
        let mut editor = editor();
        assert_eq!(editor.undo_label(), None);
        let artboard = editor.artboard().cloned().unwrap();
        editor
            .apply("Rename", &[Edit::set(artboard.clone(), "name", "Intro")])
            .unwrap();
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Rename"));
        assert_eq!(editor.redo_label(), None);
        editor.undo().unwrap();
        assert_eq!(editor.redo_label().as_deref(), Some("Redo Rename"));
        assert_eq!(editor.document().get(&artboard).unwrap().name(), "Scene 1");
    }

    #[test]
    fn a_gesture_is_one_undo_step() {
        let mut editor = editor();
        let artboard = editor.artboard().cloned().unwrap();
        editor.begin_gesture("Move");
        for x in [10.0, 20.0, 30.0] {
            editor
                .apply("Move", &[Edit::set(artboard.clone(), "x", x)])
                .unwrap();
        }
        editor.commit_gesture();
        assert!(!editor.in_gesture());
        let x = |editor: &Editor| editor.document().get(&artboard).unwrap().layer().unwrap().x;
        assert_eq!(x(&editor), 30.0);
        editor.undo().unwrap();
        assert_eq!(x(&editor), 0.0);
        assert_eq!(editor.undo_label(), None);
    }

    #[test]
    fn artboards_keep_their_version_while_others_change() {
        let mut editor = editor();
        let first = editor.artboard().cloned().unwrap();
        let (second, edits) =
            build::add_artboard(editor.document(), "Scene 2", 500.0, 500.0).unwrap();
        editor.apply("Add artboard", &edits).unwrap();
        let before = editor.artboard_version(&first);
        editor
            .apply("Rename", &[Edit::set(second.clone(), "name", "Outro")])
            .unwrap();
        assert_eq!(editor.artboard_version(&first), before);
        assert_eq!(editor.artboard_version(&second), editor.revision());
        let rect = build::default_layer(moshionly_core::NodeType::Rect).unwrap();
        let (_, edits) = build::add_layer(editor.document(), &first, rect).unwrap();
        editor.apply("Add rectangle", &edits).unwrap();
        assert_eq!(editor.artboard_version(&first), editor.revision());
        assert!(editor.artboard_version(&second) < editor.revision());
    }

    #[test]
    fn artboards_showing_a_changed_component_are_drawn_again() {
        let document = moshionly_core::io::parse(
            r##"{"format":"moshionly","version":2,"name":"Test","nodes":[
            {"id":"home","parent":null,"index":"a0","type":"artboard","width":500,"height":500},
            {"id":"main","parent":"home","index":"a0","type":"component","width":100,"height":100},
            {"id":"dot","parent":"main","index":"a0","type":"ellipse","width":20,"height":20},
            {"id":"loose","parent":"home","index":"a1","type":"rect"},
            {"id":"away","parent":null,"index":"a1","type":"artboard","x":600,"width":500,"height":500},
            {"id":"copy","parent":"away","index":"a0","type":"instance","component":"main"},
            {"id":"plain","parent":null,"index":"a2","type":"artboard","x":1200,"width":500,"height":500}
            ]}"##,
        )
        .unwrap();
        let session = SessionHandle::new(Session::new(document));
        let mut editor = Editor::new(
            session,
            Renderer::new(FontLibrary::bundled(), AssetLoader::default()),
        );
        let [home, away, plain] = ["home", "away", "plain"].map(NodeId::from);
        let version = |editor: &Editor, id: &NodeId| editor.artboard_version(id);
        // Versions are kept from the first change on.
        editor
            .apply("Move", &[Edit::set("loose", "x", 20.0)])
            .unwrap();
        let before = (version(&editor, &away), version(&editor, &plain));

        // A layer beside the component changes: the copy looks the same.
        editor
            .apply("Move", &[Edit::set("loose", "x", 40.0)])
            .unwrap();
        assert_eq!(version(&editor, &home), editor.revision());
        assert_eq!((version(&editor, &away), version(&editor, &plain)), before);

        // A layer inside it changes: the copy changes too.
        editor
            .apply("Recolour", &[Edit::set("dot", "fill", "#FF0000")])
            .unwrap();
        assert_eq!(version(&editor, &away), editor.revision());
        assert_eq!(version(&editor, &plain), before.1);

        // So does an animation of a layer inside it.
        let fade =
            build::default_animation(moshionly_core::NodeType::FadeIn, &NodeId::from("dot"), 0.0)
                .unwrap();
        let (_, edits) = build::add_animation(editor.document(), fade, None).unwrap();
        editor.apply("Add fade", &edits).unwrap();
        assert_eq!(version(&editor, &away), editor.revision());
        assert_eq!(version(&editor, &plain), before.1);
    }

    #[test]
    fn saving_as_another_file_is_noticed_without_an_edit() {
        let mut editor = editor();
        assert!(!editor.take_project_change());
        let revision = editor.revision();
        let file = std::path::absolute("elsewhere/teaser.moshi").unwrap();
        editor.session().write(|s| s.set_path(Some(file.clone())));
        assert_eq!(editor.session().revision(), revision, "not an edit");
        assert!(editor.sync());
        assert_eq!(editor.project_file(), Some(file.as_path()));
        assert!(editor.take_project_change());
        assert!(!editor.take_project_change(), "told once");
        assert!(!editor.sync(), "nothing new");
    }

    #[test]
    fn the_canvas_shows_the_design_at_rest_until_animating() {
        let mut editor = editor();
        editor.set_playhead(1200.0);
        assert_eq!(editor.view_time(), None);
        editor.set_animating(true);
        assert_eq!(editor.view_time(), Some(1200.0));
        editor.set_playhead(-5.0);
        assert_eq!(editor.playhead(), 0.0);
        let artboard = editor.artboard().cloned().unwrap();
        let scene = editor.scene(&artboard).unwrap();
        assert_eq!(scene.width, 1080.0);
        // Cached until the document or the time changes.
        assert!(Arc::ptr_eq(&scene, &editor.scene(&artboard).unwrap()));
    }
}
