//! The canvas: the artboards' pictures, what is drawn over them, and what
//! the pointer does there with each tool.

use egui::{Color32, FontId, Modifiers, Pos2, Rect, TextEdit, Ui, UiBuilder, Vec2};
use moshionly_core::NodeId;
use moshionly_core::model::{Paint, TextAlign};

use super::{Shell, Tool, canvas_menu::MenuTarget, parts, tool_bar, tool_cursor};
use crate::{
    canvas::{RenderKey, plan},
    commands::CommandId,
    editor::{
        Pick, Picked,
        create::{CreateDrag, CreateError, click_origin, tool_type},
        drag::Drag,
        gradient::GradientDrag,
        guides::GuideDrag,
        inspect::{artboard_of, text_of},
        motion::MoveDrag,
        pen::{Pen, PenPress},
        points::{Deleted, PointDrag},
        selection,
        view::union_of,
    },
    key::Key,
    theme::Theme,
    viewport::{Artboard, Handle, Overlays, Rulers, Viewport, ViewportEvent},
    widgets::Toast,
};

/// A drag on the canvas, from the moment it starts until it ends.
#[derive(Clone, Debug)]
pub(super) enum CanvasDrag {
    /// Moving, resizing or turning the selection.
    Selection(Drag),
    /// Moving the selection in the Animate tab, which makes or changes
    /// move actions.
    Animate(MoveDrag),
    /// A rubber band selecting what it touches.
    Marquee {
        /// Where the drag started, in world coordinates.
        start: Pos2,
        /// Where the pointer is now.
        current: Pos2,
        /// What was selected before, kept when Shift is held.
        base: Vec<NodeId>,
    },
    /// Moving a point of the gradient being edited.
    Gradient(GradientDrag),
    /// Drawing a new layer with a drawing tool.
    Create(CreateDrag),
    /// Pulling out the handles of the pen's newest anchor.
    PenHandles,
    /// Making or moving a guide.
    Guide(GuideDrag),
    /// Moving points or a handle of the path whose points are edited, or
    /// drawing a box that selects points.
    Points(PointDrag),
}

/// The part of the canvas the rulers mark: the box around the selection,
/// or, while animating (when the selection has no handles), around its
/// outlines.
fn ruler_extent(overlays: &Overlays) -> Option<Rect> {
    overlays
        .selection
        .map(|selection| selection.bounds())
        .or_else(|| union_of(overlays.outlines.iter().copied()))
}

/// A drag that began on a handle of the selection (or an end of a selected
/// line) as the plain drag it is for a drawing tool. Handles belong to the
/// select tool: with another tool armed, a drag that starts on a handle
/// draws, like a drag anywhere else.
fn plain_drag(event: ViewportEvent) -> ViewportEvent {
    match event {
        ViewportEvent::HandleDragStarted {
            world, modifiers, ..
        } => ViewportEvent::DragStarted { world, modifiers },
        ViewportEvent::HandleDragged {
            world, modifiers, ..
        } => ViewportEvent::Dragged { world, modifiers },
        ViewportEvent::HandleDragStopped {
            world, modifiers, ..
        } => ViewportEvent::DragStopped { world, modifiers },
        other => other,
    }
}

impl Shell {
    /// The world point the rulers count from: the top-left corner of the
    /// scene being worked on.
    fn ruler_origin(&self) -> Pos2 {
        self.editor
            .artboard()
            .and_then(|id| self.editor.artboard_rect(id))
            .map_or(Pos2::ZERO, |rect| rect.min)
    }

    /// Draws the canvas and the tool bar over it, and acts on what the
    /// pointer did. Returns the commands of the tool bar's buttons.
    pub(super) fn canvas_panel(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        clear: Rect,
    ) -> Vec<CommandId> {
        let c = &Theme::of(ui).color;
        self.clear = Some(clear);
        if !self.fitted && canvas.is_positive() {
            // A newly opened document starts with everything in view, in the
            // gap between the panels rather than underneath them.
            if let Some(bounds) = self.editor.content_bounds() {
                self.fit(canvas, bounds);
            }
            self.fitted = true;
        }
        self.canvas = Some(canvas);
        let ppp = ui.ctx().pixels_per_point();
        self.request_pictures(canvas, ppp);

        let names: Vec<(NodeId, String, Rect, Color32)> = self
            .editor
            .document()
            .artboards()
            .iter()
            .filter_map(|id| {
                let node = self.editor.document().get(id)?;
                let rect = self.editor.artboard_rect(id)?;
                let fill = artboard_of(node)
                    .and_then(|artboard| artboard.fill.as_ref())
                    .map_or(Color32::TRANSPARENT, paint_color);
                Some((id.clone(), node.name().to_owned(), rect, fill))
            })
            .collect();
        let artboards: Vec<Artboard<'_>> = names
            .iter()
            .map(|(id, name, rect, fill)| {
                let picture = self.pictures.picture(id);
                Artboard {
                    key: crate::key::Key::new(id.as_str()),
                    name: if name.is_empty() { "Scene" } else { name },
                    rect: *rect,
                    texture: picture.map(|p| p.texture.id()),
                    texture_rect: picture
                        .map(|p| p.region.translate(rect.min.to_vec2()))
                        .filter(|covered| !covered.contains_rect(*rect)),
                    fill: *fill,
                    selected: self.editor.selection.contains(id),
                }
            })
            .collect();
        // A guide that was selected stays selected until something else is,
        // or it is gone.
        self.editor.guides_shown = self.show_guides;
        if self.selected_guide.as_ref().is_some_and(|guide| {
            self.editor.guide(guide).is_none() || !self.editor.selection.is_empty()
        }) {
            self.selected_guide = None;
        }
        let (refs, lines): (Vec<_>, Vec<_>) = if self.show_guides {
            self.editor
                .guide_lines(self.selected_guide.as_ref())
                .into_iter()
                .unzip()
        } else {
            (Vec::new(), Vec::new())
        };
        self.guide_refs = refs;
        // Guides are grabbed with the select tool, and not while text or a
        // path is being made.
        let editable = !self.lock_guides
            && self.editor.tool == Tool::Select
            && self.pen.is_none()
            && self.text_edit.is_none();
        let overlays = self.overlays();
        let tool = self.editor.tool;
        let keys = self.keyboard(ui.ctx()).is_editor();
        let rulers = Rulers {
            area: clear,
            visible: self.settings.view.rulers,
            origin: self.ruler_origin(),
            extent: ruler_extent(&overlays),
            guides: &lines,
            editable,
        };
        let renaming = &mut self.scene_rename;
        let bar_shown = !self.interface_hidden;
        let (viewport, picked) = parts::panel(ui, "canvas", canvas, c.canvas, |ui| {
            let mut viewport = Viewport::new(&mut self.camera)
                .artboards(&artboards)
                .overlays(&overlays)
                .rulers(&rulers)
                .cursor(tool_cursor(tool))
                .keys(keys);
            if let Some((id, name)) = renaming.as_mut() {
                viewport = viewport.rename(Key::new(id.as_str()), name);
            }
            let viewport = viewport.show(ui, canvas);
            (
                viewport,
                // Hidden along with the panels.
                bar_shown
                    .then(|| {
                        tool_bar::tool_bar(
                            ui,
                            canvas,
                            clear,
                            tool,
                            &[self.shape, self.scene_tool],
                            self.actions.is_open(),
                            &self.commands,
                        )
                    })
                    .flatten(),
            )
        });
        drop(artboards);

        let zoom = self.camera.zoom;
        self.pointer = viewport.pointer;
        for event in viewport.events {
            self.canvas_event(event, zoom);
        }
        self.text_field(ui, canvas);
        // The hover outline shows what a click would select.
        let pointer = viewport.pointer.filter(|_| {
            self.editor.tool == Tool::Select
                && viewport.handle.is_none()
                && self.drag.is_none()
                && self.text_edit.is_none()
        });
        self.editor.update_hover(pointer, zoom);
        picked.into_iter().collect()
    }

    /// Asks for pictures of the artboards in view, at the density the zoom
    /// needs. Artboards out of view keep the picture they have.
    fn request_pictures(&mut self, canvas: Rect, pixels_per_point: f32) {
        let visible = self.camera.visible_world(canvas);
        let near = visible.expand2(visible.size() * 0.5);
        let document = std::sync::Arc::clone(self.editor.document());
        let time = self.editor.view_time();
        let skip = self.text_edit.as_ref().map(|editing| editing.id.clone());
        // While a path's points are edited the rest of the canvas is dimmed.
        let focus = self.editor.point_edit().map(|edit| edit.layer.clone());
        for id in document.artboards() {
            let Some(rect) = self.editor.artboard_rect(id) else {
                continue;
            };
            let has_picture = self.pictures.picture(id).is_some();
            if !rect.intersects(near) && has_picture {
                continue;
            }
            let previous = self.pictures.requested(id).map(|key| key.plan);
            // While playing, pictures may be drawn less sharp to keep up;
            // they are sharp again when playback stops.
            let sharpness = if self.playback.is_playing() {
                self.quality.factor()
            } else {
                1.0
            };
            let plan = plan(
                rect.size(),
                visible.translate(-rect.min.to_vec2()),
                self.camera.zoom * sharpness,
                pixels_per_point,
                previous.as_ref(),
            );
            let key = RenderKey {
                revision: self.editor.artboard_version(id),
                time,
                plan,
                skip: skip
                    .clone()
                    .filter(|layer| document.artboard_of(layer).is_some_and(|a| a.id == *id)),
                // Every scene, so that the others dim as well.
                focus: focus.clone(),
            };
            self.pictures.request(id, &document, key);
        }
    }

    /// What is drawn over the artboards: the selection with its handles,
    /// the hover outline, a marquee, snapping guides, a path being drawn,
    /// the points of a path being edited and the box of text being edited.
    fn overlays(&mut self) -> Overlays {
        let mut overlays = Overlays {
            show_size: true,
            ..Overlays::default()
        };
        if let Some(editing) = &self.text_edit {
            let id = editing.id.clone();
            overlays.editing = self.editor.box_of(&id);
            return overlays;
        }
        if let Some(pen) = &self.pen {
            overlays.pen = Some(pen.overlay(self.pointer, self.camera.zoom));
            return overlays;
        }
        if self.editor.point_edit().is_some() {
            // Only the path's points and what they snap to: no box, no
            // hover outline of other layers.
            let zoom = self.camera.zoom;
            let hover = self
                .pointer
                .filter(|_| self.drag.is_none())
                .and_then(|world| self.editor.point_hit(world, zoom));
            overlays.points = self.editor.points_overlay(hover);
            if let Some(CanvasDrag::Points(drag)) = &self.drag {
                overlays.marquee = drag.marquee();
            }
            overlays.guides.clone_from(&self.guides);
            overlays.show_size = false;
            return overlays;
        }
        let ids: Vec<_> = self
            .editor
            .selection
            .ids()
            .iter()
            .filter(|id| !self.editor.is_hidden_on_canvas(id))
            .cloned()
            .collect();
        if ids.len() > 1 {
            overlays.outlines = ids.iter().filter_map(|id| self.editor.box_of(id)).collect();
        }
        if self.editor.is_animating() {
            // Animating, a drag makes a move; size and turn are animated
            // from the Animate tab, so the box has no handles.
            overlays.outlines.extend(self.editor.selection_box());
            overlays.show_size = false;
            overlays.paths = self
                .editor
                .motion_paths()
                .into_iter()
                .map(|path| (path.points, path.stops))
                .collect();
        } else if self.editor.selection.inside().is_some() {
            // Inside a copy of a component a layer can be changed but not
            // moved or resized, which belong to the main: it is outlined,
            // with no handles.
            overlays.outlines.extend(self.editor.selection_box());
            overlays.show_size = false;
        } else if let Some(line) = self.editor.handled_line() {
            // A line is held by its two ends, not by a box around them.
            overlays.line = Some([line.start, line.end]);
            overlays.show_size = false;
        } else {
            overlays.selection = self.editor.selection_box();
            // The handles of a gradient show while its Fill section does,
            // and the inspector is on screen to show it: the Animate tab
            // is the other branch, and Vibe takes the panel's place.
            if self.inspector.fill_open() && !self.is_vibe_showing() {
                overlays.gradient = self.editor.gradient_handles();
            }
        }
        if let Some(hover) = self.editor.hover.clone()
            && !self.editor.selection.contains(&hover)
            && !self.editor.is_hidden_on_canvas(&hover)
        {
            overlays.hover = self.editor.box_of(&hover);
        }
        if let Some(CanvasDrag::Marquee { start, current, .. }) = &self.drag {
            overlays.marquee = Some(Rect::from_two_pos(*start, *current));
        }
        overlays.guides.clone_from(&self.guides);
        overlays.measurements.clone_from(&self.guide_measurements);
        overlays
    }

    /// Acts on one thing the pointer did on the canvas.
    fn canvas_event(&mut self, event: ViewportEvent, zoom: f32) {
        if let ViewportEvent::ArtboardNameEdited { key, name } = &event {
            self.finish_scene_rename(key, name.as_deref());
            return;
        }
        // The press that closed the canvas menu was only for the menu; the
        // right click that opens another menu is not.
        if self.menu_swallow
            && !matches!(
                event,
                ViewportEvent::SecondaryClicked { .. }
                    | ViewportEvent::ArtboardNameSecondaryClicked { .. }
            )
        {
            return;
        }
        // Pressing anywhere on the canvas commits text being edited.
        if self.text_edit.is_some()
            && matches!(
                event,
                ViewportEvent::Clicked { .. }
                    | ViewportEvent::SecondaryClicked { .. }
                    | ViewportEvent::DragStarted { .. }
                    | ViewportEvent::HandleDragStarted { .. }
                    | ViewportEvent::ArtboardNameClicked { .. }
                    | ViewportEvent::ArtboardNameSecondaryClicked { .. }
                    | ViewportEvent::ArtboardNameDragStarted { .. }
                    | ViewportEvent::GuideClicked { .. }
                    | ViewportEvent::GuideDragStarted { .. }
            )
        {
            self.finish_text_edit();
            if matches!(event, ViewportEvent::Clicked { .. }) {
                return;
            }
        }
        // Pressing on anything else lets go of a selected guide.
        if matches!(
            event,
            ViewportEvent::Clicked { .. }
                | ViewportEvent::DragStarted { .. }
                | ViewportEvent::HandleDragStarted { .. }
                | ViewportEvent::ArtboardNameClicked { .. }
                | ViewportEvent::ArtboardNameDragStarted { .. }
        ) {
            self.selected_guide = None;
        }
        if matches!(
            event,
            ViewportEvent::GuideClicked { .. }
                | ViewportEvent::GuideDragStarted { .. }
                | ViewportEvent::GuideDragged { .. }
                | ViewportEvent::GuideDragStopped { .. }
        ) {
            self.guide_event(event, zoom);
            return;
        }
        match self.editor.tool {
            Tool::Select | Tool::Image if self.editor.point_edit().is_some() => {
                self.points_event(event, zoom);
            }
            Tool::Select | Tool::Image => self.select_event(event, zoom),
            Tool::Pen => self.pen_event(event, zoom),
            tool => self.draw_event(tool, event, zoom),
        }
    }

    /// The select tool: selecting, moving, resizing and turning.
    fn select_event(&mut self, event: ViewportEvent, zoom: f32) {
        match event {
            ViewportEvent::Clicked { world, modifiers } => {
                self.editor.click(world, modifiers, zoom);
            }
            ViewportEvent::DoubleClicked { world, .. } => {
                // A path that is the one selected layer goes on to its
                // points, as text goes on to its words.
                if self.editor.path_to_edit(world, zoom).is_some() {
                    self.start_point_edit();
                } else if let Some(text) = self.editor.double_click(world, zoom) {
                    self.text_edit = self.editor.begin_text_edit(&text, false);
                }
            }
            ViewportEvent::ArtboardNameClicked { key, modifiers } => {
                self.select_named_scene(&key, modifiers);
            }
            ViewportEvent::ArtboardNameDoubleClicked { key } => self.start_scene_rename(&key),
            // Taken before the tools see events.
            ViewportEvent::ArtboardNameEdited { .. } => {}
            ViewportEvent::ArtboardNameDragStarted {
                key,
                world,
                modifiers,
            } => self.start_scene_drag(&key, world, modifiers),
            ViewportEvent::SecondaryClicked { world, screen } => {
                self.right_click(world, screen, zoom);
            }
            ViewportEvent::ArtboardNameSecondaryClicked { key, screen } => {
                self.right_click_scene_name(&key, screen);
            }
            ViewportEvent::DragStarted { world, modifiers } => {
                self.start_drag(world, modifiers, zoom);
            }
            ViewportEvent::HandleDragStarted {
                handle: Handle::Gradient(handle),
                ..
            } => {
                self.drag = self
                    .editor
                    .begin_gradient_drag(handle)
                    .map(CanvasDrag::Gradient);
            }
            ViewportEvent::HandleDragStarted { handle, world, .. } => {
                self.drag = self
                    .editor
                    .begin_handle(handle, world)
                    .map(CanvasDrag::Selection);
            }
            ViewportEvent::Dragged { world, modifiers }
            | ViewportEvent::HandleDragged {
                world, modifiers, ..
            } => self.continue_drag(world, modifiers, zoom),
            ViewportEvent::DragStopped { .. } | ViewportEvent::HandleDragStopped { .. } => {
                self.stop_drag();
            }
            // Taken before the tools see events.
            ViewportEvent::GuideDragStarted { .. }
            | ViewportEvent::GuideDragged { .. }
            | ViewportEvent::GuideDragStopped { .. }
            | ViewportEvent::GuideClicked { .. } => {}
        }
    }

    /// Starts editing the points of the selected path layer, and says why it
    /// could not. The select tool is the one that edits points.
    pub(super) fn start_point_edit(&mut self) {
        if let Err(reason) = self.editor.points_target() {
            self.toasts.push(Toast::info(reason));
            return;
        }
        self.editor.tool = Tool::Select;
        self.editor.begin_point_edit();
    }

    /// Edit points as a command: starts editing the points of the selected
    /// path, or finishes when they are being edited.
    pub(super) fn toggle_point_edit(&mut self) {
        if self.editor.point_edit().is_some() {
            self.editor.end_point_edit();
        } else {
            self.start_point_edit();
        }
    }

    /// Close path and Open path as commands, on the points that are selected.
    pub(super) fn close_or_open_path(&mut self, close: bool) {
        let result = if close {
            self.editor.close_path()
        } else {
            self.editor.open_path()
        };
        if let Err(error) = result {
            self.toasts.push(Toast::error(error.problem.message));
        }
    }

    /// Delete while points are edited: the selected points go, and the points
    /// either side are joined (Shift cuts the path there instead). When every
    /// point is selected the layer goes, as it would be left with no path.
    pub(super) fn delete_points(&mut self, cut: bool) {
        match self.editor.delete_points(!cut) {
            Ok(Deleted::WholePath) => {
                self.editor.end_point_edit();
                self.delete_selection();
            }
            Ok(_) => {}
            Err(error) => self.toasts.push(Toast::error(error.problem.message)),
        }
    }

    /// The select tool while the points of a path are edited: points are
    /// selected, moved and added; everything else the tool does waits until
    /// the mode is left.
    fn points_event(&mut self, event: ViewportEvent, zoom: f32) {
        let result = match event {
            ViewportEvent::Clicked { world, modifiers } => {
                self.editor.click_points(world, modifiers, zoom)
            }
            ViewportEvent::DoubleClicked { world, .. } => {
                self.editor.double_click_point(world, zoom)
            }
            ViewportEvent::DragStarted { world, modifiers }
            | ViewportEvent::HandleDragStarted {
                world, modifiers, ..
            } => {
                self.drag = self
                    .editor
                    .begin_point_drag(world, modifiers, zoom)
                    .map(CanvasDrag::Points);
                Ok(())
            }
            ViewportEvent::Dragged { world, modifiers }
            | ViewportEvent::HandleDragged {
                world, modifiers, ..
            } => {
                self.continue_drag(world, modifiers, zoom);
                Ok(())
            }
            ViewportEvent::DragStopped { .. } | ViewportEvent::HandleDragStopped { .. } => {
                self.stop_drag();
                Ok(())
            }
            // The menu of layers is for the layers, not for points.
            ViewportEvent::SecondaryClicked { .. } => Ok(()),
            other => {
                self.select_event(other, zoom);
                Ok(())
            }
        };
        if let Err(error) = result {
            self.toasts.push(Toast::error(error.problem.message));
        }
    }

    /// Acts on a click on a guide, or a drag of a guide or from a ruler.
    fn guide_event(&mut self, event: ViewportEvent, zoom: f32) {
        match event {
            ViewportEvent::GuideClicked { guide, .. } => {
                if let Some(reference) = self.guide_refs.get(guide).cloned() {
                    // A guide is selected instead of layers, not with them.
                    self.editor.selection.clear();
                    self.editor.set_actions([]);
                    self.editor.set_artboard(Some(reference.scene.clone()));
                    self.selected_guide = Some(reference);
                }
            }
            ViewportEvent::GuideDragStarted { guide, axis, .. } => {
                if self.lock_guides {
                    return;
                }
                let reference = guide.and_then(|index| self.guide_refs.get(index).cloned());
                if guide.is_some() && reference.is_none() {
                    return;
                }
                match &reference {
                    // Grabbing a guide selects it, for Delete.
                    Some(reference) => {
                        self.editor.selection.clear();
                        self.editor.set_actions([]);
                        self.editor.set_artboard(Some(reference.scene.clone()));
                        self.selected_guide = Some(reference.clone());
                    }
                    // A new guide would not be seen while they are hidden.
                    None => {
                        self.show_guides = true;
                        self.editor.guides_shown = true;
                        self.selected_guide = None;
                    }
                }
                self.drag = Some(CanvasDrag::Guide(self.editor.begin_guide(reference, axis)));
            }
            ViewportEvent::GuideDragged {
                world,
                modifiers,
                off,
            } => {
                if let Some(CanvasDrag::Guide(drag)) = &mut self.drag {
                    match self.editor.drag_guide(drag, world, modifiers, zoom, off) {
                        Ok(shown) => self.guide_measurements = shown.measurements,
                        Err(error) => self.abandon_guide_drag(&error.problem.message),
                    }
                }
            }
            ViewportEvent::GuideDragStopped {
                world,
                modifiers,
                off,
            } => {
                if let Some(CanvasDrag::Guide(mut drag)) = self.drag.take() {
                    // The pointer may have moved since the last step.
                    match self
                        .editor
                        .drag_guide(&mut drag, world, modifiers, zoom, off)
                    {
                        Ok(_) => self.finish_guide_drag(drag),
                        Err(error) => {
                            self.drag = Some(CanvasDrag::Guide(drag));
                            self.abandon_guide_drag(&error.problem.message);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Ends a guide drag: what it did stays, as one undo step.
    fn finish_guide_drag(&mut self, drag: GuideDrag) {
        let full = drag.found_full();
        // The guides after a removed one move up, so a selection by place
        // would name the wrong guide.
        if drag.removes_a_guide() {
            self.selected_guide = None;
        }
        self.editor.end_guide(drag);
        self.guide_measurements.clear();
        if full {
            self.toasts
                .push(Toast::warning("A scene can have 200 guides at most."));
        }
    }

    /// Stops a guide drag that went wrong, with nothing changed.
    fn abandon_guide_drag(&mut self, message: &str) {
        self.toasts.push(Toast::error(message.to_owned()));
        let _ = self.editor.cancel_gesture();
        self.drag = None;
        self.guide_measurements.clear();
    }

    /// Removes the selected guide as one undo step.
    pub(super) fn delete_selected_guide(&mut self) {
        if let Some(guide) = self.selected_guide.take()
            && let Err(error) = self.editor.remove_guide(&guide)
        {
            self.toasts.push(Toast::error(error.problem.to_string()));
        }
    }

    /// Removes every guide of the scene being worked on, as one undo step.
    pub(super) fn clear_guides(&mut self) {
        let Some(scene) = self.editor.artboard().cloned() else {
            return;
        };
        self.selected_guide = None;
        if let Err(error) = self.editor.clear_guides(&scene) {
            self.toasts.push(Toast::error(error.problem.to_string()));
        }
    }

    /// A right click at `world` (`screen` on screen) opens the canvas menu.
    /// A right click on a layer that is not selected selects it first; on
    /// one that is selected, or inside the box around the selection, the
    /// menu is for the whole selection; elsewhere it is the canvas's.
    fn right_click(&mut self, world: Pos2, screen: Pos2, zoom: f32) {
        // The pointer belongs to the drag in progress.
        if self.drag.is_some() {
            return;
        }
        let target = self.editor.layer_at(world, Pick::Normal, zoom);
        let in_selection_box = self
            .editor
            .selection_box()
            .is_some_and(|selection| selection.contains(world));
        let menu = if let Some(target) = target {
            if !self.editor.selection.contains(&target.id) {
                self.editor.selection.select_picked(target);
            }
            MenuTarget::Layers
        } else if in_selection_box && !self.editor.selection.is_empty() {
            MenuTarget::Layers
        } else {
            MenuTarget::Canvas
        };
        // What is selected may be only scenes, which have a menu of their own.
        let document = self.editor.document();
        let only_scenes = !self.editor.selection.is_empty()
            && self.editor.selection.ids().iter().all(|id| {
                document
                    .get(id)
                    .is_some_and(|node| node.node_type() == moshionly_core::NodeType::Artboard)
            });
        let menu = match menu {
            MenuTarget::Layers if only_scenes => MenuTarget::Scene,
            other => other,
        };
        if menu == MenuTarget::Canvas {
            self.enter_scene_at(world);
        }
        self.open_canvas_menu(menu, screen);
    }

    /// A right click on the empty canvas is about the scene under the
    /// pointer, as a click there is: it becomes the current scene, and a
    /// selection that is not inside it is let go of, so that "Select all"
    /// and "Paste here" work on this scene and not on the one that was
    /// selected. Off every scene nothing changes.
    fn enter_scene_at(&mut self, world: Pos2) {
        let Some(scene) = self.editor.artboard_at(world) else {
            return;
        };
        let document = self.editor.document();
        let inside = self.editor.selection.ids().iter().all(|id| {
            document
                .artboard_of(id)
                .is_some_and(|artboard| artboard.id == scene)
        });
        if !inside {
            self.editor.selection.clear();
        }
        self.editor.set_artboard(Some(scene));
    }

    /// A right click on the name of the scene `key`: the scene is selected,
    /// and its menu opens.
    fn right_click_scene_name(&mut self, key: &Key, screen: Pos2) {
        let id = NodeId::from(key.as_str());
        if self.drag.is_some() || !self.editor.document().contains(&id) {
            return;
        }
        self.editor.selection.select(id.clone());
        self.editor.set_artboard(Some(id));
        self.open_canvas_menu(MenuTarget::Scene, screen);
    }

    /// The drawing tools: a click places a layer at its default size, a drag
    /// draws it. Afterwards the select tool comes back.
    fn draw_event(&mut self, tool: Tool, event: ViewportEvent, zoom: f32) {
        let text = tool == Tool::Text;
        match plain_drag(event) {
            ViewportEvent::Clicked { world, .. } => {
                let at = click_origin(world);
                if text {
                    // Adding text and typing it is one undo step.
                    self.editor.begin_gesture("Add text");
                    match self.editor.create_at(tool, at) {
                        Ok(id) => self.text_edit = self.editor.begin_text_edit(&id, true),
                        Err(error) => {
                            let _ = self.editor.cancel_gesture();
                            self.toasts.push(Toast::warning(error.to_string()));
                        }
                    }
                } else if let Err(error) = self.editor.create_at(tool, at) {
                    self.toasts.push(Toast::warning(error.to_string()));
                }
                self.editor.tool = Tool::Select;
            }
            ViewportEvent::DragStarted { world, modifiers } => {
                match self.editor.begin_create(tool, world, modifiers, zoom) {
                    Ok(drag) => self.drag = Some(CanvasDrag::Create(drag)),
                    Err(error) => {
                        self.toasts.push(Toast::warning(error.to_string()));
                        self.editor.tool = Tool::Select;
                    }
                }
            }
            ViewportEvent::Dragged { world, modifiers } => {
                if let Some(CanvasDrag::Create(drag)) = &self.drag {
                    let drag = drag.clone();
                    match self.editor.drag_create(&drag, world, modifiers, zoom) {
                        Ok(guides) => self.guides = guides,
                        Err(error) => self.toasts.push(Toast::error(error.to_string())),
                    }
                }
            }
            ViewportEvent::DragStopped { .. } => {
                if let Some(CanvasDrag::Create(drag)) = self.drag.take() {
                    if drag.text {
                        // The words are typed next, in the same undo step.
                        self.text_edit = self.editor.begin_text_edit(&drag.id, true);
                    } else {
                        self.editor.end_create(&drag);
                    }
                }
                self.guides.clear();
                self.editor.tool = Tool::Select;
            }
            _ => {}
        }
        if tool_type(tool).is_none() {
            self.editor.tool = Tool::Select;
        }
    }

    /// The pen: clicks add corners, drags add curves, the first anchor
    /// closes the path.
    fn pen_event(&mut self, event: ViewportEvent, zoom: f32) {
        let press = |shell: &mut Self, world: Pos2| -> bool {
            if shell.pen.is_none() {
                match shell.editor.artboard_at(world) {
                    Some(artboard) => shell.pen = Some(Pen::new(artboard)),
                    None => {
                        shell
                            .toasts
                            .push(Toast::warning(CreateError::NoArtboard.to_string()));
                        return false;
                    }
                }
            }
            let closed = shell
                .pen
                .as_mut()
                .is_some_and(|pen| pen.press(world, zoom) == PenPress::Closed);
            if closed {
                shell.finish_pen(true);
                return false;
            }
            true
        };
        match plain_drag(event) {
            ViewportEvent::Clicked { world, .. } => {
                press(self, world);
            }
            ViewportEvent::DragStarted { world, .. } => {
                if press(self, world) {
                    self.drag = Some(CanvasDrag::PenHandles);
                }
            }
            ViewportEvent::Dragged { world, .. } => {
                if let (Some(CanvasDrag::PenHandles), Some(pen)) = (&self.drag, &mut self.pen) {
                    pen.pull_handles(world);
                }
            }
            ViewportEvent::DragStopped { .. } => self.drag = None,
            _ => {}
        }
    }

    /// Ends the path being drawn with the pen and goes back to the select
    /// tool. A path with fewer than two anchors is dropped.
    pub(super) fn finish_pen(&mut self, closed: bool) {
        if let Some(pen) = self.pen.take() {
            match self.editor.finish_pen(&pen, closed) {
                Ok(_) => {}
                Err(error) => self.toasts.push(Toast::error(error.to_string())),
            }
        }
        self.drag = None;
        self.editor.tool = Tool::Select;
    }

    /// Commits text being edited on the canvas.
    pub(super) fn finish_text_edit(&mut self) {
        if let Some(editing) = self.text_edit.take()
            && let Err(error) = self.editor.finish_text_edit(editing)
        {
            self.toasts.push(Toast::error(error.problem.message));
        }
    }

    /// The text field over text being edited: in the layer's place, at its
    /// size on screen, in its colour.
    fn text_field(&mut self, ui: &mut Ui, canvas: Rect) {
        let Some(editing) = &mut self.text_edit else {
            return;
        };
        let document = std::sync::Arc::clone(self.editor.document());
        let Some(text) = document.get(&editing.id).and_then(text_of) else {
            self.text_edit = None;
            return;
        };
        let zoom = self.camera.zoom;
        let id = editing.id.clone();
        let Some(area) = self.editor.box_of(&id) else {
            return;
        };
        let editing = self.text_edit.as_mut().expect("checked above");
        let top_left = self
            .camera
            .world_to_screen(canvas, area.center - area.size / 2.0);
        let width = area.size.x * zoom;
        let wraps = text.auto_size != moshionly_core::model::AutoSize::WidthAndHeight;
        let color = text
            .fill
            .as_ref()
            .map_or(Color32::BLACK, |paint| paint_color(paint).to_opaque());
        let size = (text.font_size as f32 * zoom).max(1.0);
        let room = Rect::from_min_max(top_left, canvas.max.max(top_left + Vec2::splat(4.0)));
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("text-edit", id.as_str()))
                .max_rect(room),
        );
        child.set_clip_rect(canvas.intersect(ui.clip_rect()));
        let align = match text.align {
            TextAlign::Left => egui::Align2::LEFT_TOP,
            TextAlign::Center => egui::Align2::CENTER_TOP,
            TextAlign::Right => egui::Align2::RIGHT_TOP,
        };
        let field = TextEdit::multiline(&mut editing.buffer)
            .id_salt("canvas-text")
            .font(FontId::proportional(size))
            .text_color(color)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .background_color(Color32::TRANSPARENT)
            .align(align)
            .desired_rows(1)
            .desired_width(if wraps {
                width.max(size)
            } else {
                f32::INFINITY
            });
        let response = child.add(field).accessible_name("Text");
        if !response.has_focus() && !response.lost_focus() {
            response.request_focus();
        }
        if response.lost_focus() {
            self.finish_text_edit();
        }
    }

    /// Starts changing the name of the scene `key` in place.
    pub(super) fn start_scene_rename(&mut self, key: &Key) {
        let id = NodeId::from(key.as_str());
        if let Some(node) = self.editor.document().get(&id) {
            let name = crate::widgets::NameEdit::new(node.name());
            self.scene_rename = Some((id, name));
        }
    }

    /// Ends changing a scene's name: `name` becomes its name as one undo
    /// step, unless it was cancelled (`None`), is empty or is the same.
    fn finish_scene_rename(&mut self, key: &Key, name: Option<&str>) {
        self.scene_rename = None;
        let id = NodeId::from(key.as_str());
        let Some(old) = self
            .editor
            .document()
            .get(&id)
            .map(|node| node.name().to_owned())
        else {
            return;
        };
        if let Some(name) = name
            .map(str::trim)
            .filter(|name| !name.is_empty() && *name != old)
        {
            self.apply_or_toast(
                "Rename scene",
                &[moshionly_core::Edit::set(id, "name", name)],
            );
        }
    }

    /// Selects the scene named by a click on its title.
    fn select_named_scene(&mut self, key: &Key, modifiers: Modifiers) {
        let id = NodeId::from(key.as_str());
        if !self.editor.document().contains(&id) {
            return;
        }
        if modifiers.shift {
            self.editor.selection.toggle(id.clone());
        } else {
            self.editor.selection.select(id.clone());
        }
        self.editor.set_artboard(Some(id));
    }

    /// Starts moving the scene named by a drag on its title. A locked scene
    /// is selected and left where it is.
    fn start_scene_drag(&mut self, key: &Key, world: Pos2, modifiers: Modifiers) {
        let id = NodeId::from(key.as_str());
        if !self.editor.document().contains(&id) {
            return;
        }
        let held = selection::is_held(self.editor.document(), &id);
        if !self.editor.selection.contains(&id) {
            self.select_named_scene(key, modifiers);
        } else {
            self.editor.set_artboard(Some(id.clone()));
        }
        if held || self.editor.selection.is_empty() {
            return;
        }
        self.begin_selection_drag(world, modifiers);
    }

    /// Starts a drag at `world`: on the selection it moves the selection, on
    /// another layer it selects and moves that layer, on the body of a
    /// scene that is selected or empty it moves the scene, and elsewhere
    /// (the empty part of a scene with layers included) it draws a marquee.
    /// Alt moves a copy. A scene's name always moves it: see
    /// [`start_scene_drag`](Self::start_scene_drag).
    fn start_drag(&mut self, world: Pos2, modifiers: Modifiers, zoom: f32) {
        let pick = if modifiers.command {
            Pick::Deep
        } else {
            Pick::Normal
        };
        let target = self.editor.layer_at(world, pick, zoom);
        let document = std::sync::Arc::clone(self.editor.document());
        let ids = self.editor.selection.ids().to_vec();
        let selected = |id: &NodeId| {
            ids.contains(id) || ids.iter().any(|other| document.is_ancestor(other, id))
        };
        let moves = match target {
            Some(target) if selected(&target.id) => true,
            Some(target) => {
                self.select_for_drag(target, modifiers);
                true
            }
            // Inside the selection's box, when something in it can move: a
            // selection that is all locked (a locked scene picked by its
            // name, say) lets the drag fall through to a marquee.
            None if !self.editor.drag_ids().is_empty()
                && self
                    .editor
                    .selection_box()
                    .is_some_and(|b| b.contains(world)) =>
            {
                true
            }
            // No layer under the pointer: a selected or empty scene moves
            // like a frame; on any other scene the drag selects its layers.
            None => match self.editor.scene_to_move(world) {
                Some(scene) => {
                    self.select_for_drag(Picked::plain(scene.clone()), modifiers);
                    self.editor.set_artboard(Some(scene));
                    true
                }
                None => false,
            },
        };
        if moves && !self.editor.selection.is_empty() {
            self.begin_selection_drag(world, modifiers);
        } else {
            self.start_marquee(world, modifiers);
        }
    }

    /// Selects `id` for a drag that started on it. Shift adds or removes it.
    fn select_for_drag(&mut self, picked: Picked, modifiers: Modifiers) {
        if modifiers.shift {
            self.editor.selection.toggle_picked(picked);
        } else {
            self.editor.selection.select_picked(picked);
        }
    }

    /// Opens a move of whatever is selected. In the Animate tab a layer's
    /// drag makes a move action; a scene has no such action, so it moves on
    /// the canvas either way.
    fn begin_selection_drag(&mut self, world: Pos2, modifiers: Modifiers) {
        if self.editor.is_animating() {
            match self.editor.begin_animate_move(world) {
                // A layer's drag in the Animate tab makes or edits a move.
                Ok(Some(drag)) => {
                    self.drag = Some(CanvasDrag::Animate(drag));
                    return;
                }
                // Nothing but scenes: they move on the canvas, as in Design.
                Ok(None) => {}
                Err(error) => {
                    self.toasts.push(Toast::error(error.to_string()));
                    return;
                }
            }
        }
        self.drag = self
            .editor
            .begin_move(world, modifiers.alt)
            .map(CanvasDrag::Selection);
    }

    /// Carries a drag on to `world`.
    fn continue_drag(&mut self, world: Pos2, modifiers: Modifiers, zoom: f32) {
        match &mut self.drag {
            Some(CanvasDrag::Selection(drag)) => {
                let drag = drag.clone();
                match self.editor.drag_to(&drag, world, modifiers, zoom) {
                    Ok(guides) => self.guides = guides,
                    Err(error) => {
                        self.toasts.push(Toast::error(error.problem.message));
                        let _ = self.editor.cancel_gesture();
                        self.drag = None;
                        self.guides.clear();
                    }
                }
            }
            Some(CanvasDrag::Gradient(drag)) => {
                let drag = drag.clone();
                if let Err(error) = self.editor.drag_gradient(&drag, world, modifiers.shift) {
                    self.toasts.push(Toast::error(error.problem.message));
                    let _ = self.editor.cancel_gesture();
                    self.drag = None;
                }
            }
            Some(CanvasDrag::Animate(drag)) => {
                let drag = drag.clone();
                if let Err(error) = self.editor.drag_animate_move(&drag, world, modifiers) {
                    self.toasts.push(Toast::error(error.problem.message));
                    let _ = self.editor.cancel_gesture();
                    self.drag = None;
                }
            }
            Some(CanvasDrag::Marquee {
                start,
                current,
                base,
            }) => {
                *current = world;
                let rect = Rect::from_two_pos(*start, world);
                let base = base.clone();
                let hits = self.editor.marquee_hits(rect);
                self.editor.selection.set(base);
                self.editor.selection.extend(hits);
            }
            Some(CanvasDrag::Points(drag)) => {
                match self.editor.drag_points(drag, world, modifiers, zoom) {
                    Ok(guides) => self.guides = guides,
                    Err(error) => {
                        self.toasts.push(Toast::error(error.problem.message));
                        let _ = self.editor.cancel_gesture();
                        self.drag = None;
                        self.guides.clear();
                    }
                }
            }
            _ => {}
        }
    }

    /// Ends whatever drag is going on on the canvas, before something else
    /// changes the document: a move, resize or turn becomes its undo step,
    /// a drawn shape is kept, a text box with no words yet is dropped, and
    /// a marquee stops. A path being drawn with the pen is left to go on.
    pub(super) fn end_canvas_drag(&mut self) {
        match self.drag.take() {
            Some(CanvasDrag::Selection(_)) => self.editor.end_drag(),
            Some(CanvasDrag::Gradient(_)) => self.editor.end_gradient_drag(),
            Some(CanvasDrag::Animate(drag)) => self.editor.end_animate_move(&drag),
            Some(CanvasDrag::Create(drag)) => {
                if drag.text {
                    if let Err(error) = self.editor.cancel_gesture() {
                        self.toasts.push(Toast::error(error.problem.message));
                    }
                } else {
                    self.editor.end_create(&drag);
                }
                self.editor.tool = Tool::Select;
            }
            Some(CanvasDrag::Guide(drag)) => self.finish_guide_drag(drag),
            Some(CanvasDrag::Points(drag)) => self.editor.end_point_drag(&drag),
            Some(CanvasDrag::Marquee { .. }) | None => {}
            Some(pen @ CanvasDrag::PenHandles) => self.drag = Some(pen),
        }
        self.guides.clear();
    }

    /// Ends a drag of the select tool.
    fn stop_drag(&mut self) {
        match self.drag.take() {
            Some(CanvasDrag::Selection(_)) => self.editor.end_drag(),
            Some(CanvasDrag::Gradient(_)) => self.editor.end_gradient_drag(),
            Some(CanvasDrag::Animate(drag)) => self.editor.end_animate_move(&drag),
            Some(CanvasDrag::Points(drag)) => self.editor.end_point_drag(&drag),
            _ => {}
        }
        self.guides.clear();
    }

    /// Starts a marquee at `world`. Shift keeps what is selected, except
    /// layers inside a copy of a component, which are let go of.
    fn start_marquee(&mut self, world: Pos2, modifiers: Modifiers) {
        let base = if modifiers.shift && self.editor.selection.inside().is_none() {
            self.editor.selection.ids().to_vec()
        } else {
            self.editor.selection.clear();
            Vec::new()
        };
        if let Some(artboard) = self.editor.artboard_at(world) {
            self.editor.set_artboard(Some(artboard));
        }
        self.drag = Some(CanvasDrag::Marquee {
            start: world,
            current: world,
            base,
        });
    }
}

/// The colour an artboard shows before its picture arrives: its fill, or
/// the first colour of a gradient.
fn paint_color(paint: &Paint) -> Color32 {
    let color = match paint {
        Paint::Solid(color) => *color,
        Paint::Gradient(gradient) => gradient
            .stops()
            .first()
            .map_or(moshionly_core::Color::WHITE, |stop| stop.color),
    };
    Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

#[cfg(test)]
mod tests {
    use egui::pos2;
    use moshionly_agent::SessionHandle;
    use moshionly_render::{AssetLoader, FontLibrary, Renderer};

    use super::*;
    use crate::settings::Settings;

    /// A scene at 0,0 and one far away at 4000,-200, the far one holding
    /// two layers.
    fn shell() -> Shell {
        let document = moshionly_core::io::parse(
            r##"{"format":"moshionly","version":5,"name":"Rulers","nodes":[
            {"id":"home","parent":null,"index":"a0","type":"artboard","width":800,"height":600},
            {"id":"far","parent":null,"index":"a1","type":"artboard","x":4000,"y":-200,
             "width":800,"height":600},
            {"id":"one","parent":"far","index":"a0","type":"rect","x":10,"y":20,
             "width":100,"height":50},
            {"id":"two","parent":"far","index":"a1","type":"rect","x":300,"y":200,
             "width":40,"height":40}
            ]}"##,
        )
        .unwrap();
        let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
        let mut shell = Shell::headless(
            Settings::default(),
            SessionHandle::from_document(document),
            renderer,
        );
        shell.editor_mut().set_artboard(Some(NodeId::from("far")));
        shell
    }

    fn extent(shell: &mut Shell) -> Option<Rect> {
        ruler_extent(&shell.overlays())
    }

    #[test]
    fn the_rulers_count_from_the_corner_of_the_scene_being_worked_on() {
        let mut shell = shell();
        assert_eq!(shell.ruler_origin(), pos2(4000.0, -200.0));
        shell.editor_mut().set_artboard(Some(NodeId::from("home")));
        assert_eq!(shell.ruler_origin(), pos2(0.0, 0.0));
        shell.editor_mut().set_artboard(None);
        assert_eq!(shell.ruler_origin(), Pos2::ZERO, "no scene, no offset");
    }

    #[test]
    fn the_rulers_mark_the_selection_whether_it_is_one_layer_several_or_a_scene() {
        let mut shell = shell();
        assert_eq!(extent(&mut shell), None, "nothing selected, nothing marked");

        shell.editor_mut().selection.select(NodeId::from("one"));
        let one = Rect::from_min_max(pos2(4010.0, -180.0), pos2(4110.0, -130.0));
        assert_eq!(extent(&mut shell), Some(one));

        shell
            .editor_mut()
            .selection
            .set(vec![NodeId::from("one"), NodeId::from("two")]);
        let both = Rect::from_min_max(pos2(4010.0, -180.0), pos2(4340.0, 40.0));
        assert_eq!(extent(&mut shell), Some(both));
        // Animating draws the layers' outlines instead of one box with
        // handles, and the rulers mark the same part.
        shell.editor_mut().set_animating(true);
        assert_eq!(extent(&mut shell), Some(both));
        shell.editor_mut().set_animating(false);

        shell.editor_mut().selection.select(NodeId::from("far"));
        let scene = Rect::from_min_max(pos2(4000.0, -200.0), pos2(4800.0, 400.0));
        assert_eq!(extent(&mut shell), Some(scene));
    }
}
