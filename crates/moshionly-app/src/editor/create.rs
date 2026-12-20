//! Making new layers with the tools of the tool bar.
//!
//! A drag draws the layer from corner to corner (Shift for a square or a
//! circle, Alt from the centre), a click places it at its default size. A
//! line or an arrow is drawn from its first end to its second (Shift holds
//! it to steps of 45 degrees); see [`line`](super::line).
//! Shapes, text, lines and frames go into the scene under the pointer, and
//! inside the deepest frame there when the pointer is over one; off every
//! scene a frame draws nothing and says so. A scene can be drawn anywhere
//! and is never inside anything. The new layer is named after its type with
//! the next free number, and drawing it is one undo step.

use std::path::Path;

use egui::{Modifiers, Pos2, Rect, Vec2, pos2, vec2};
use moshionly_agent::{Host, Tools};
use moshionly_core::model::NodeData;
use moshionly_core::{Affine, Edit, EditError, Family, NodeId, NodeType, Point, build};
use serde_json::{Value, json};

use super::Editor;
use super::describe::{next_name, type_label};
use super::drag::{SNAP_DISTANCE, snaps};
use super::inspect::tidy;
use super::line::{DEFAULT_LINE, constrained, snapped_end};
use super::snap::{SnapTargets, snap_point};
use crate::shell::Tool;

/// The side of a shape placed with a click.
pub const DEFAULT_SHAPE: f32 = 100.0;

/// The side of an artboard placed with a click.
pub const DEFAULT_ARTBOARD: f32 = 1080.0;

/// The largest share of the artboard a placed image covers.
pub(super) const IMAGE_SHARE: f32 = 0.8;

/// Why a layer could not be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CreateError {
    /// There is no artboard to put a layer in.
    #[error("Layers go inside a scene. Draw on one, or draw a scene first with A.")]
    NoArtboard,
    /// A frame was drawn where there is no scene to hold it.
    #[error("Frames go inside a scene. Draw the frame on a scene, or draw a scene first.")]
    FrameOutsideAScene,
    /// The tool does not make layers.
    #[error("This tool does not draw layers.")]
    NotADrawingTool,
    /// The document refused the new layer.
    #[error("{0}")]
    Refused(String),
}

impl From<EditError> for CreateError {
    fn from(error: EditError) -> Self {
        CreateError::Refused(error.problem.message)
    }
}

impl From<build::BuildError> for CreateError {
    fn from(error: build::BuildError) -> Self {
        CreateError::Refused(error.to_string())
    }
}

/// The node type a drawing tool makes.
pub fn tool_type(tool: Tool) -> Option<NodeType> {
    Some(match tool {
        Tool::Artboard => NodeType::Artboard,
        Tool::Frame => NodeType::Frame,
        Tool::Rectangle => NodeType::Rect,
        Tool::Ellipse => NodeType::Ellipse,
        Tool::Star => NodeType::Star,
        Tool::Line | Tool::Arrow => NodeType::Path,
        Tool::Text => NodeType::Text,
        Tool::Select | Tool::Pen | Tool::Image => return None,
    })
}

/// The rectangle drawn by a drag from `start` to `end`: Shift makes it a
/// square, Alt makes `start` its centre.
pub fn drawn_rect(start: Pos2, end: Pos2, modifiers: Modifiers) -> Rect {
    let mut delta = end - start;
    if modifiers.shift {
        let side = delta.x.abs().max(delta.y.abs());
        delta = vec2(side.copysign(delta.x), side.copysign(delta.y));
    }
    if modifiers.alt {
        Rect::from_center_size(start, delta.abs() * 2.0)
    } else {
        Rect::from_two_pos(start, start + delta)
    }
}

/// A shape being drawn by a drag.
#[derive(Clone, Debug)]
pub struct CreateDrag {
    /// The new node.
    pub id: NodeId,
    /// Where the drag started.
    pub start: Pos2,
    /// From the canvas to the coordinates of what holds the new node: the
    /// scene it is in, or the frame inside that (for a scene: the canvas
    /// itself).
    pub to_local: Affine,
    /// What the dragged corner snaps to.
    pub targets: SnapTargets,
    /// Whether it is text, which gets a fixed width when drawn.
    pub text: bool,
    /// Whether it is a line or an arrow, drawn from `start` to the pointer.
    pub line: bool,
}

/// Where a new node goes: what holds it, and how the canvas maps into that
/// holder's own coordinates, which the node's `x` and `y` are in.
#[derive(Clone, Debug)]
struct Home {
    /// The scene the node is in, `None` for a scene itself.
    scene: Option<NodeId>,
    /// The node that holds it: the scene, or a frame in it. `None` for a
    /// scene, which has no parent.
    parent: Option<NodeId>,
    /// From the canvas to the holder's coordinates.
    to_local: Affine,
}

impl Home {
    /// The rectangle `world`, on the canvas, in the holder's coordinates.
    fn local(&self, world: Rect) -> Rect {
        Self::local_in(&self.to_local, world)
    }

    /// The rectangle `world`, on the canvas, in the coordinates `to_local`
    /// leads to: the one with the same two opposite corners there.
    fn local_in(to_local: &Affine, world: Rect) -> Rect {
        let at = |corner: Pos2| {
            let moved = to_local.apply(Point::new(f64::from(corner.x), f64::from(corner.y)));
            pos2(moved.x as f32, moved.y as f32)
        };
        Rect::from_two_pos(at(world.min), at(world.max))
    }
}

impl Editor {
    /// Where a node of `ty` drawn at `world` goes. A scene goes on the
    /// canvas. Other layers go into the deepest frame under the pointer, or
    /// into the scene under it when there is no frame there.
    fn home_for(&self, ty: NodeType, world: Pos2) -> Result<Home, CreateError> {
        if ty == NodeType::Artboard {
            return Ok(Home {
                scene: None,
                parent: None,
                to_local: Affine::IDENTITY,
            });
        }
        let Some(scene) = self.artboard_at(world) else {
            return Err(if ty == NodeType::Frame {
                CreateError::FrameOutsideAScene
            } else {
                CreateError::NoArtboard
            });
        };
        let origin = self
            .artboard_rect(&scene)
            .ok_or(CreateError::NoArtboard)?
            .min;
        let into_scene = Affine::translate(-f64::from(origin.x), -f64::from(origin.y));
        let frame = self.frame_at(&scene, world);
        // A frame that cannot be turned back (it is scaled to nothing) holds
        // nothing the pointer could be in: the scene holds the new one.
        let inside = frame.as_ref().and_then(|frame| {
            let back = self.document.world_transform(frame)?.invert()?;
            Some((frame.clone(), back * into_scene))
        });
        Ok(match inside {
            Some((frame, to_local)) => Home {
                scene: Some(scene),
                parent: Some(frame),
                to_local,
            },
            None => Home {
                parent: Some(scene.clone()),
                scene: Some(scene),
                to_local: into_scene,
            },
        })
    }

    /// The deepest frame under `world` on a scene, and where `world` is in
    /// that frame's own coordinates: where "Paste here" puts layers when the
    /// pointer is over a frame. `None` off every scene and where no frame is.
    pub fn frame_home(&self, world: Pos2) -> Option<(NodeId, Pos2)> {
        let scene = self.artboard_at(world)?;
        let frame = self.frame_at(&scene, world)?;
        let board = self.artboard_rect(&scene)?;
        let back = self.document.world_transform(&frame)?.invert()?;
        let inside = back.apply(Point::new(
            f64::from(world.x - board.min.x),
            f64::from(world.y - board.min.y),
        ));
        Some((frame, pos2(inside.x as f32, inside.y as f32)))
    }

    /// The layer data for a new node of `ty`, named with the next free
    /// number, with its box at `rect` relative to its artboard.
    fn new_layer(&self, ty: NodeType, rect: Rect) -> Option<NodeData> {
        let mut data = build::default_layer(ty)?;
        let base = if ty == NodeType::Artboard {
            "Scene"
        } else {
            type_label(ty)
        };
        let names: Vec<&str> = self
            .document
            .nodes_unordered()
            .filter(|node| node.node_type() == ty)
            .map(|node| node.name())
            .collect();
        // Text is named by its words, so a new text layer has no name.
        let name = if ty == NodeType::Text {
            String::new()
        } else {
            next_name(base, names)
        };
        if let NodeData::Text(text) = &mut data {
            text.content.clear();
        }
        let layer = data.layer_mut()?;
        layer.name = name;
        layer.x = tidy(f64::from(rect.min.x));
        layer.y = tidy(f64::from(rect.min.y));
        if rect.width() > 0.0 && ty != NodeType::Text {
            layer.width = tidy(f64::from(rect.width()));
            layer.height = tidy(f64::from(rect.height()));
        }
        Some(data)
    }

    /// Adds a node of `ty` with its box at `world` on the canvas, in the place
    /// `home` says. Returns its id.
    fn add_node(&mut self, ty: NodeType, world: Rect, home: &Home) -> Result<NodeId, CreateError> {
        let (id, edits) = match &home.parent {
            None => {
                let data = self
                    .new_layer(ty, world)
                    .ok_or(CreateError::NotADrawingTool)?;
                let index = build::last_index(&self.document, None, Family::Layer)?;
                let node = moshionly_core::Node::new(data).with_index(index);
                (node.id.clone(), vec![Edit::add(node)])
            }
            Some(parent) => {
                let data = self
                    .new_layer(ty, home.local(world))
                    .ok_or(CreateError::NotADrawingTool)?;
                build::add_layer(&self.document, parent, data)?
            }
        };
        self.apply(&format!("Add {}", type_label(ty).to_lowercase()), &edits)?;
        Ok(id)
    }

    /// Places a node of the tool's type at its default size with its
    /// top-left corner at `world`, selects it and returns it. One undo step.
    pub fn create_at(&mut self, tool: Tool, world: Pos2) -> Result<NodeId, CreateError> {
        let ty = tool_type(tool).ok_or(CreateError::NotADrawingTool)?;
        if tool.is_line() {
            let home = self.home_for(ty, world)?;
            let end = world + vec2(DEFAULT_LINE, 0.0);
            let id = self.add_line(tool, world, end, home.parent.as_ref())?;
            self.selection.select(id.clone());
            return Ok(id);
        }
        let side = if ty == NodeType::Artboard {
            DEFAULT_ARTBOARD
        } else {
            DEFAULT_SHAPE
        };
        // Text starts as a point and grows with what is typed.
        let rect = if ty == NodeType::Text {
            Rect::from_min_size(world, Vec2::ZERO)
        } else {
            Rect::from_min_size(world, Vec2::splat(side))
        };
        let home = self.home_for(ty, world)?;
        let id = self.add_node(ty, rect, &home)?;
        self.selection.select(id.clone());
        Ok(id)
    }

    /// Starts drawing a node of the tool's type from `world`. Opens a
    /// gesture that [`end_create`](Self::end_create) closes. The first end
    /// of a line or an arrow snaps like its second end does (Ctrl turns it
    /// off); the corner of a shape does not.
    pub fn begin_create(
        &mut self,
        tool: Tool,
        world: Pos2,
        modifiers: Modifiers,
        zoom: f32,
    ) -> Result<CreateDrag, CreateError> {
        let ty = tool_type(tool).ok_or(CreateError::NotADrawingTool)?;
        let home = self.home_for(ty, world)?;
        let artboard = home.scene.clone();
        let what = match tool {
            Tool::Line => "line".to_owned(),
            Tool::Arrow => "arrow".to_owned(),
            _ => type_label(ty).to_lowercase(),
        };
        self.begin_gesture(&format!("Add {what}"));
        let rect = Rect::from_min_size(world, Vec2::splat(1.0));
        let added = if tool.is_line() {
            self.add_line(tool, world, world, home.parent.as_ref())
        } else {
            self.add_node(ty, rect, &home)
        };
        let id = match added {
            Ok(id) => id,
            Err(error) => {
                let _ = self.cancel_gesture();
                return Err(error);
            }
        };
        let rects: Vec<Rect> = if ty == NodeType::Artboard {
            self.document
                .artboards()
                .iter()
                .filter(|other| **other != id)
                .filter_map(|other| self.artboard_rect(other))
                .collect()
        } else {
            let mut rects = Vec::new();
            if let Some(artboard) = &artboard {
                rects.extend(self.artboard_rect(artboard));
                let layers: Vec<NodeId> = self
                    .document
                    .walk(artboard, Family::Layer)
                    .map(|(_, node)| node.id.clone())
                    .filter(|other| *other != id)
                    .collect();
                for layer in layers {
                    if let Some(b) = self.drawn_box_of(&layer) {
                        rects.push(b.bounds());
                    }
                }
            }
            rects
        };
        let mut targets = SnapTargets::from_rects(rects);
        if ty != NodeType::Artboard
            && let Some(artboard) = &artboard
        {
            self.add_guide_targets(&mut targets, artboard);
        }
        let mut start = world;
        if tool.is_line() && snaps(modifiers) {
            let threshold = SNAP_DISTANCE / zoom.max(1e-3);
            start += snap_point(world, &targets, threshold, true, true).offset;
            if start != world
                && let Err(error) = self.set_line(&id, start, start, "Draw")
            {
                let _ = self.cancel_gesture();
                return Err(error.into());
            }
        }
        Ok(CreateDrag {
            id,
            start,
            to_local: home.to_local,
            targets,
            text: ty == NodeType::Text,
            line: tool.is_line(),
        })
    }

    /// Draws the node out to `world`. Returns the snapping guides.
    pub fn drag_create(
        &mut self,
        drag: &CreateDrag,
        world: Pos2,
        modifiers: Modifiers,
        zoom: f32,
    ) -> Result<Vec<[Pos2; 2]>, CreateError> {
        if drag.line {
            let mut end = world;
            if modifiers.shift {
                end = constrained(drag.start, end);
            }
            let mut guides = Vec::new();
            if snaps(modifiers) {
                let threshold = SNAP_DISTANCE / zoom.max(1e-3);
                (end, guides) =
                    snapped_end(drag.start, end, &drag.targets, threshold, modifiers.shift);
            }
            self.set_line(&drag.id, drag.start, end, "Draw")?;
            return Ok(guides);
        }
        let mut end = world;
        let mut guides = Vec::new();
        if snaps(modifiers) {
            let snapped = snap_point(
                world,
                &drag.targets,
                SNAP_DISTANCE / zoom.max(1e-3),
                true,
                true,
            );
            end += snapped.offset;
            guides = snapped.guides;
        }
        let rect = Home::local_in(&drag.to_local, drawn_rect(drag.start, end, modifiers));
        let mut patch = serde_json::Map::new();
        patch.insert("x".into(), tidy(f64::from(rect.min.x)).into());
        patch.insert("y".into(), tidy(f64::from(rect.min.y)).into());
        patch.insert(
            "width".into(),
            tidy(f64::from(rect.width().max(1.0))).into(),
        );
        if drag.text {
            // A text box drawn by a drag keeps its width and wraps.
            patch.insert("auto_size".into(), json!("height"));
        } else {
            patch.insert(
                "height".into(),
                tidy(f64::from(rect.height().max(1.0))).into(),
            );
        }
        self.apply("Draw", &[Edit::update(drag.id.clone(), patch)])?;
        Ok(guides)
    }

    /// Finishes drawing: the new node is selected and the drawing is one
    /// undo step.
    pub fn end_create(&mut self, drag: &CreateDrag) {
        self.commit_gesture();
        if self.document.contains(&drag.id) {
            self.selection.select(drag.id.clone());
            self.follow_selection();
        }
    }

    /// Brings image files into the project and places them as image layers,
    /// centred on `at` (or on the current artboard), as one undo step.
    ///
    /// Each image is copied into the project's `assets` folder when the
    /// project has been saved, exactly as the agent's `import_image` tool
    /// does it, and is shown at its own size, made smaller when it would
    /// not fit the artboard. Returns the new layers and a message for each
    /// file that could not be used.
    pub fn import_images(
        &mut self,
        paths: &[&Path],
        at: Option<Pos2>,
    ) -> (Vec<NodeId>, Vec<String>) {
        let mut problems = Vec::new();
        let artboard = at
            .and_then(|at| self.artboard_at(at))
            .or_else(|| self.artboard.clone());
        let Some(artboard) = artboard else {
            problems.push(CreateError::NoArtboard.to_string());
            return (Vec::new(), problems);
        };
        let Some(board) = self.artboard_rect(&artboard) else {
            return (Vec::new(), problems);
        };
        let center = at.unwrap_or(board.center());
        let tools = Tools::new(self.session.clone(), Host::new());
        let mut edits = Vec::new();
        let mut ids = Vec::new();
        let mut working = (*self.document).clone();
        for (n, path) in paths.iter().enumerate() {
            let file = path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            let output = tools.call("import_image", json!({ "source": path.to_string_lossy() }));
            let text = output.joined_text();
            if output.is_error {
                problems.push(format!("Could not use {file}: {}", first_sentence(&text)));
                continue;
            }
            let Ok(result) = serde_json::from_str::<Value>(&text) else {
                problems.push(format!("Could not use {file}."));
                continue;
            };
            let (Some(source), Some(width), Some(height)) = (
                result["source"].as_str(),
                result["width"].as_f64(),
                result["height"].as_f64(),
            ) else {
                problems.push(format!("Could not use {file}."));
                continue;
            };
            let size = fitted(
                vec2(width as f32, height as f32),
                board.size() * IMAGE_SHARE,
            );
            // Several images fan out a little so none hides another.
            let offset = vec2(24.0, 24.0) * n as f32;
            let rect =
                Rect::from_center_size(center + offset, size).translate(-board.min.to_vec2());
            let stem = path
                .file_stem()
                .map_or_else(|| "Image".to_owned(), |s| s.to_string_lossy().into_owned());
            let Some(mut data) = build::default_layer(NodeType::Image) else {
                continue;
            };
            if let NodeData::Image(image) = &mut data {
                image.source = source.to_owned();
                image.layer.name = stem;
                image.layer.x = tidy(f64::from(rect.min.x));
                image.layer.y = tidy(f64::from(rect.min.y));
                image.layer.width = tidy(f64::from(rect.width()));
                image.layer.height = tidy(f64::from(rect.height()));
            }
            match build::add_layer(&working, &artboard, data) {
                Ok((id, more)) => {
                    if working.apply(&more).is_ok() {
                        edits.extend(more);
                        ids.push(id);
                    }
                }
                Err(error) => problems.push(error.to_string()),
            }
        }
        if !edits.is_empty() {
            let summary = if ids.len() == 1 {
                "Add image"
            } else {
                "Add images"
            };
            match self.apply(summary, &edits) {
                Ok(_) => self.selection.set(ids.clone()),
                Err(error) => {
                    problems.push(error.problem.message);
                    ids.clear();
                }
            }
        }
        (ids, problems)
    }
}

impl Editor {
    /// Copies an image file into the project's assets folder the way the
    /// agent's `import_image` tool does, and returns the source to give an
    /// image layer with the image's size in pixels.
    pub fn import_file(&self, path: &Path) -> Result<(String, f64, f64), String> {
        let file = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let tools = Tools::new(self.session.clone(), Host::new());
        let output = tools.call("import_image", json!({ "source": path.to_string_lossy() }));
        let text = output.joined_text();
        if output.is_error {
            return Err(format!("Could not use {file}: {}", first_sentence(&text)));
        }
        let result: Value =
            serde_json::from_str(&text).map_err(|_| format!("Could not use {file}."))?;
        match (
            result["source"].as_str(),
            result["width"].as_f64(),
            result["height"].as_f64(),
        ) {
            (Some(source), Some(width), Some(height)) => Ok((source.to_owned(), width, height)),
            _ => Err(format!("Could not use {file}.")),
        }
    }

    /// Shows the image at `path` in the image layers `ids`, which keep
    /// their boxes. One undo step.
    pub fn replace_image(&mut self, ids: &[NodeId], path: &Path) -> Result<(), String> {
        let (source, ..) = self.import_file(path)?;
        let edits: Vec<Edit> = ids
            .iter()
            .map(|id| Edit::set(id.clone(), "source", source.clone()))
            .collect();
        self.apply_in_copy("Replace image", &edits)
            .map(|_| ())
            .map_err(|error| error.problem.message)
    }
}

/// `size` made smaller, keeping its proportions, until it fits in `room`.
pub fn fitted(size: Vec2, room: Vec2) -> Vec2 {
    if size.x <= 0.0 || size.y <= 0.0 {
        return Vec2::splat(DEFAULT_SHAPE);
    }
    let scale = (room.x / size.x).min(room.y / size.y).min(1.0);
    (size * scale).max(Vec2::splat(1.0))
}

/// The first sentence of a message.
pub(super) fn first_sentence(text: &str) -> String {
    let text = text.trim();
    match text.find(". ") {
        Some(end) => text[..=end].to_owned(),
        None => text.to_owned(),
    }
}

/// Where a click with a drawing tool puts the layer's top-left corner.
pub fn click_origin(world: Pos2) -> Pos2 {
    pos2(world.x.round(), world.y.round())
}

#[cfg(test)]
mod tests {
    use moshionly_core::model::AutoSize;

    use super::super::view::tests::editor;
    use super::*;
    use crate::editor::inspect::text_of;

    fn layer(editor: &Editor, id: &NodeId) -> moshionly_core::model::LayerProps {
        editor.document().get(id).unwrap().layer().unwrap().clone()
    }

    #[test]
    fn a_drag_draws_a_rectangle_inside_the_artboard() {
        let mut editor = editor();
        let drag = editor
            .begin_create(Tool::Rectangle, pos2(203.0, 503.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_create(&drag, pos2(353.0, 603.0), Modifiers::CTRL, 1.0)
            .unwrap();
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        let node = editor.document().get(&id).unwrap();
        assert_eq!(node.node_type(), NodeType::Rect);
        assert_eq!(node.name(), "Rectangle 1");
        assert_eq!(node.parent.as_ref().unwrap(), &NodeId::from("ab"));
        let l = layer(&editor, &id);
        assert_eq!((l.x, l.y, l.width, l.height), (203.0, 503.0, 150.0, 100.0));
        // One undo takes it away.
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Add rectangle"));
        editor.undo().unwrap();
        assert!(!editor.document().contains(&id));
    }

    #[test]
    fn shift_draws_a_circle_and_alt_draws_from_the_centre() {
        assert_eq!(
            drawn_rect(pos2(0.0, 0.0), pos2(30.0, -10.0), Modifiers::SHIFT),
            Rect::from_min_max(pos2(0.0, -30.0), pos2(30.0, 0.0))
        );
        assert_eq!(
            drawn_rect(pos2(50.0, 50.0), pos2(60.0, 70.0), Modifiers::ALT),
            Rect::from_min_max(pos2(40.0, 30.0), pos2(60.0, 70.0))
        );
        let mut editor = editor();
        let drag = editor
            .begin_create(Tool::Ellipse, pos2(200.0, 500.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_create(
                &drag,
                pos2(240.0, 520.0),
                Modifiers::SHIFT | Modifiers::CTRL,
                1.0,
            )
            .unwrap();
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        let l = layer(&editor, &id);
        assert_eq!((l.width, l.height), (40.0, 40.0));
        assert_eq!(editor.document().get(&id).unwrap().name(), "Ellipse 1");
    }

    #[test]
    fn a_click_places_a_default_shape_and_names_count_up() {
        let mut editor = editor();
        let first = editor.create_at(Tool::Star, pos2(300.0, 600.0)).unwrap();
        let second = editor.create_at(Tool::Star, pos2(500.0, 600.0)).unwrap();
        let l = layer(&editor, &first);
        assert_eq!((l.x, l.y, l.width, l.height), (300.0, 600.0, 100.0, 100.0));
        assert_eq!(editor.document().get(&second).unwrap().name(), "Star 2");
        assert_eq!(editor.selection.ids(), [second]);
    }

    #[test]
    fn drawing_snaps_the_corner_to_a_guide_and_not_while_guides_are_hidden() {
        let draw = |editor: &mut Editor, modifiers: Modifiers| {
            let drag = editor
                .begin_create(Tool::Rectangle, pos2(800.0, 800.0), Modifiers::NONE, 1.0)
                .unwrap();
            // The guide is at 900, and nothing else is near 897 or 863.
            let guides = editor
                .drag_create(&drag, pos2(897.0, 863.0), modifiers, 1.0)
                .unwrap();
            editor.end_create(&drag);
            let id = editor.selection.single().unwrap().clone();
            let l = layer(editor, &id);
            (l.width, l.height, guides)
        };
        let with_guides = || {
            let mut editor = editor();
            editor
                .apply(
                    "Guides",
                    &[moshionly_core::Edit::set(
                        "ab",
                        "guides",
                        serde_json::json!([
                            { "axis": "vertical", "position": 900 },
                            { "axis": "horizontal", "position": 860 }
                        ]),
                    )],
                )
                .unwrap();
            editor
        };
        let (width, height, guides) = draw(&mut with_guides(), Modifiers::NONE);
        assert_eq!((width, height), (100.0, 60.0));
        assert!(guides.contains(&[pos2(900.0, 0.0), pos2(900.0, 1000.0)]));
        // Ctrl skips snapping, as for every other line.
        let (width, height, guides) = draw(&mut with_guides(), Modifiers::CTRL);
        assert_eq!((width, height), (97.0, 63.0));
        assert!(guides.is_empty());
        // Hidden guides are not in the way.
        let mut hidden = with_guides();
        hidden.guides_shown = false;
        let (width, height, _) = draw(&mut hidden, Modifiers::NONE);
        assert_eq!((width, height), (97.0, 63.0));
        // A guide of another scene is not this scene's.
        let mut other = editor();
        other
            .apply(
                "Guides",
                &[moshionly_core::Edit::set(
                    "ab2",
                    "guides",
                    serde_json::json!([{ "axis": "vertical", "position": -200 }]),
                )],
            )
            .unwrap();
        // The second scene's guide is at 900 on the canvas too.
        let (width, _, _) = draw(&mut other, Modifiers::NONE);
        assert_eq!(width, 97.0);
    }

    #[test]
    fn drawing_snaps_the_corner() {
        let mut editor = editor();
        let drag = editor
            .begin_create(Tool::Rectangle, pos2(203.0, 503.0), Modifiers::NONE, 1.0)
            .unwrap();
        // The artboard's right edge is at 1000.
        let guides = editor
            .drag_create(&drag, pos2(997.0, 603.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        assert_eq!(layer(&editor, &id).width, 797.0);
        assert!(!guides.is_empty());
    }

    /// The two ends of the line `id` on the canvas.
    fn ends_of(editor: &Editor, id: &NodeId) -> (Pos2, Pos2) {
        let line = editor.line_ends(id).expect("it is a line");
        (line.start, line.end)
    }

    #[test]
    fn a_drag_draws_a_line_from_where_it_began_to_the_pointer() {
        let mut editor = editor();
        let drag = editor
            .begin_create(Tool::Line, pos2(200.0, 500.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_create(&drag, pos2(333.0, 417.0), Modifiers::CTRL, 1.0)
            .unwrap();
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        let node = editor.document().get(&id).unwrap();
        assert_eq!(node.node_type(), NodeType::Path);
        assert_eq!(node.name(), "Line 1");
        assert_eq!(
            ends_of(&editor, &id),
            (pos2(200.0, 500.0), pos2(333.0, 417.0))
        );
        // One undo takes it away, and says what it was.
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Add line"));
        editor.undo().unwrap();
        assert!(!editor.document().contains(&id));
    }

    #[test]
    fn shift_holds_a_line_to_steps_of_45_degrees_and_an_arrow_has_a_head() {
        let mut editor = editor();
        let drag = editor
            .begin_create(Tool::Arrow, pos2(200.0, 500.0), Modifiers::NONE, 1.0)
            .unwrap();
        let shift = Modifiers::SHIFT | Modifiers::CTRL;
        editor
            .drag_create(&drag, pos2(400.0, 512.0), shift, 1.0)
            .unwrap();
        let (start, end) = ends_of(&editor, &drag.id);
        assert_eq!(end.y, start.y, "close to flat, so flat");
        editor
            .drag_create(&drag, pos2(300.0, 610.0), shift, 1.0)
            .unwrap();
        let (start, end) = ends_of(&editor, &drag.id);
        assert!(((end.x - start.x) - (end.y - start.y)).abs() < 1e-3);
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        let stroke = match &editor.document().get(&id).unwrap().data {
            moshionly_core::model::NodeData::Path(path) => path.stroke.clone().unwrap(),
            _ => panic!("an arrow is a path"),
        };
        assert_eq!(
            stroke.end_style,
            moshionly_core::model::EndStyle::TriangleArrow
        );
        assert_eq!(editor.document().get(&id).unwrap().name(), "Arrow 1");
    }

    #[test]
    fn a_line_snaps_its_end_to_the_edges_of_what_is_around_it() {
        let mut editor = editor();
        let drag = editor
            .begin_create(Tool::Line, pos2(200.0, 800.0), Modifiers::NONE, 1.0)
            .unwrap();
        // The artboard's right edge is at 1000, and the loose rect's left
        // edge at 700.
        let guides = editor
            .drag_create(&drag, pos2(997.0, 700.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(ends_of(&editor, &drag.id).1.x, 1000.0);
        assert!(!guides.is_empty());
        // Ctrl turns snapping off.
        editor
            .drag_create(&drag, pos2(997.0, 700.0), Modifiers::CTRL, 1.0)
            .unwrap();
        assert_eq!(ends_of(&editor, &drag.id).1.x, 997.0);
        editor.end_create(&drag);
    }

    #[test]
    fn a_line_snaps_its_start_too_and_a_shape_does_not() {
        let mut editor = editor();
        // The artboard's right edge is at 1000, and nothing else is near.
        let drag = editor
            .begin_create(Tool::Arrow, pos2(997.0, 880.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(drag.start, pos2(1000.0, 880.0));
        assert_eq!(ends_of(&editor, &drag.id).0, pos2(1000.0, 880.0));
        // The end is drawn from the snapped start, which stays put.
        editor
            .drag_create(&drag, pos2(800.0, 880.0), Modifiers::CTRL, 1.0)
            .unwrap();
        assert_eq!(
            ends_of(&editor, &drag.id),
            (pos2(1000.0, 880.0), pos2(800.0, 880.0))
        );
        editor.end_create(&drag);
        // Still one undo step, which takes the whole arrow away.
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Add arrow"));
        editor.undo().unwrap();
        assert!(!editor.document().contains(&drag.id));
        // Far from any edge it starts where the pointer went down, and the
        // zoom sets how far an edge reaches: 6 screen points.
        let drag = editor
            .begin_create(Tool::Line, pos2(990.0, 880.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(drag.start, pos2(990.0, 880.0));
        editor.cancel_gesture().unwrap();
        let drag = editor
            .begin_create(Tool::Line, pos2(990.0, 880.0), Modifiers::NONE, 0.5)
            .unwrap();
        assert_eq!(drag.start, pos2(1000.0, 880.0));
        editor.cancel_gesture().unwrap();
        // Ctrl turns snapping off, as it does for the end.
        let drag = editor
            .begin_create(Tool::Line, pos2(997.0, 880.0), Modifiers::CTRL, 1.0)
            .unwrap();
        assert_eq!(drag.start, pos2(997.0, 880.0));
        editor.cancel_gesture().unwrap();
        // The first corner of a shape is where the pointer went down.
        let drag = editor
            .begin_create(Tool::Rectangle, pos2(997.0, 880.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(drag.start, pos2(997.0, 880.0));
        editor.cancel_gesture().unwrap();
    }

    #[test]
    fn a_line_snaps_both_ends_to_a_guide_and_not_while_guides_are_hidden() {
        let with_guides = || {
            let mut editor = editor();
            editor
                .apply(
                    "Guides",
                    &[moshionly_core::Edit::set(
                        "ab",
                        "guides",
                        serde_json::json!([
                            { "axis": "vertical", "position": 900 },
                            { "axis": "horizontal", "position": 860 }
                        ]),
                    )],
                )
                .unwrap();
            editor
        };
        // The vertical guide is at 900 and the horizontal one at 860;
        // nothing else is near 897 or 863.
        let mut editor = with_guides();
        let drag = editor
            .begin_create(Tool::Line, pos2(897.0, 600.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(drag.start, pos2(900.0, 600.0));
        editor
            .drag_create(&drag, pos2(300.0, 863.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(
            ends_of(&editor, &drag.id),
            (pos2(900.0, 600.0), pos2(300.0, 860.0))
        );
        editor.end_create(&drag);
        // Hidden guides are not in the way, at either end.
        let mut hidden = with_guides();
        hidden.guides_shown = false;
        let drag = hidden
            .begin_create(Tool::Line, pos2(897.0, 600.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(drag.start, pos2(897.0, 600.0));
        hidden
            .drag_create(&drag, pos2(300.0, 863.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(ends_of(&hidden, &drag.id).1, pos2(300.0, 863.0));
        hidden.end_create(&drag);
    }

    #[test]
    fn a_click_places_a_line_a_hundred_pixels_long() {
        let mut editor = editor();
        let id = editor.create_at(Tool::Arrow, pos2(300.0, 600.0)).unwrap();
        assert_eq!(editor.selection.single(), Some(&id));
        assert_eq!(
            ends_of(&editor, &id),
            (pos2(300.0, 600.0), pos2(400.0, 600.0))
        );
        assert_eq!(
            editor.create_at(Tool::Line, pos2(1050.0, 50.0)),
            Err(CreateError::NoArtboard)
        );
    }

    #[test]
    fn shapes_need_an_artboard_but_artboards_go_anywhere() {
        let mut editor = editor();
        assert_eq!(
            editor.create_at(Tool::Rectangle, pos2(1050.0, 50.0)),
            Err(CreateError::NoArtboard)
        );
        assert!(
            editor
                .begin_create(Tool::Ellipse, pos2(1050.0, 50.0), Modifiers::NONE, 1.0)
                .is_err()
        );
        assert!(
            !editor.in_gesture(),
            "a refused drawing leaves no gesture open"
        );
        let drag = editor
            .begin_create(Tool::Artboard, pos2(2000.0, 0.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_create(&drag, pos2(2400.0, 300.0), Modifiers::CTRL, 1.0)
            .unwrap();
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        let node = editor.document().get(&id).unwrap();
        assert_eq!(node.node_type(), NodeType::Artboard);
        assert_eq!(node.name(), "Scene 1");
        let l = layer(&editor, &id);
        assert_eq!((l.x, l.y, l.width, l.height), (2000.0, 0.0, 400.0, 300.0));
        let clicked = editor.create_at(Tool::Artboard, pos2(3000.0, 0.0)).unwrap();
        assert_eq!(layer(&editor, &clicked).width, 1080.0);
    }

    #[test]
    fn text_drawn_by_a_drag_wraps_at_its_width() {
        let mut editor = editor();
        let drag = editor
            .begin_create(Tool::Text, pos2(100.0, 600.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_create(&drag, pos2(400.0, 700.0), Modifiers::CTRL, 1.0)
            .unwrap();
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        let node = editor.document().get(&id).unwrap();
        let text = text_of(node).unwrap();
        assert_eq!(text.auto_size, AutoSize::Height);
        assert_eq!(text.layer.width, 300.0);
        let clicked = editor.create_at(Tool::Text, pos2(100.0, 800.0)).unwrap();
        let text = text_of(editor.document().get(&clicked).unwrap()).unwrap();
        assert_eq!(text.auto_size, AutoSize::WidthAndHeight);
        assert_eq!(click_origin(pos2(1.4, 2.6)), pos2(1.0, 3.0));
    }

    #[test]
    fn images_fit_the_artboard() {
        assert_eq!(
            fitted(vec2(400.0, 200.0), vec2(800.0, 800.0)),
            vec2(400.0, 200.0)
        );
        assert_eq!(
            fitted(vec2(4000.0, 2000.0), vec2(800.0, 800.0)),
            vec2(800.0, 400.0)
        );
        assert_eq!(
            fitted(vec2(0.0, 10.0), vec2(800.0, 800.0)),
            Vec2::splat(DEFAULT_SHAPE)
        );
    }

    #[test]
    fn an_image_file_becomes_an_image_layer() {
        let folder =
            std::env::temp_dir().join(format!("moshionly-app-image-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let png = folder.join("dot.png");
        // A 2 by 1 PNG, written out by hand so the test needs no encoder.
        let bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0xF4, 0x22, 0x7F, 0x8A, 0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x60, 0x80, 0x01, 0x00, 0x00, 0x09, 0x00, 0x01, 0x5C, 0xCD, 0xFF, 0x69,
            0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        std::fs::write(&png, bytes).unwrap();
        let missing = folder.join("missing.png");
        let mut editor = editor();
        let (ids, problems) = editor.import_images(
            &[png.as_path(), missing.as_path()],
            Some(pos2(500.0, 500.0)),
        );
        assert_eq!(ids.len(), 1, "{problems:?}");
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("missing.png"), "{problems:?}");
        let node = editor.document().get(&ids[0]).unwrap();
        assert_eq!(node.name(), "dot");
        let l = node.layer().unwrap();
        assert_eq!((l.width, l.height), (2.0, 1.0));
        assert_eq!((l.x, l.y), (499.0, 499.5));
        assert_eq!(editor.selection.ids(), ids.as_slice());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Draws a frame from `from` to `to` on the canvas and returns its id.
    fn draw_frame(editor: &mut Editor, from: Pos2, to: Pos2) -> NodeId {
        let drag = editor
            .begin_create(Tool::Frame, from, Modifiers::NONE, 1.0)
            .unwrap();
        editor.drag_create(&drag, to, Modifiers::CTRL, 1.0).unwrap();
        editor.end_create(&drag);
        editor.selection.single().unwrap().clone()
    }

    #[test]
    fn a_frame_is_drawn_straight_into_the_scene_when_no_frame_is_there() {
        let mut editor = editor();
        let id = draw_frame(&mut editor, pos2(550.0, 150.0), pos2(650.0, 250.0));
        let node = editor.document().get(&id).unwrap();
        assert_eq!(node.node_type(), NodeType::Frame);
        assert_eq!(node.name(), "Frame 1");
        assert_eq!(node.parent.as_ref().unwrap(), &NodeId::from("ab"));
        // It shows on the white scene: a white frame there looks like nothing.
        let fill = node.data.fill().and_then(|fill| fill.as_solid());
        assert!(fill.is_some_and(|fill| fill != moshionly_core::Color::WHITE));
        let l = layer(&editor, &id);
        assert_eq!((l.x, l.y, l.width, l.height), (550.0, 150.0, 100.0, 100.0));
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Add frame"));
        editor.undo().unwrap();
        assert!(!editor.document().contains(&id), "one undo takes it away");
    }

    #[test]
    fn a_frame_drawn_inside_a_frame_goes_into_it_at_any_depth() {
        let mut editor = editor();
        let outer = draw_frame(&mut editor, pos2(550.0, 450.0), pos2(950.0, 850.0));
        let middle = draw_frame(&mut editor, pos2(600.0, 500.0), pos2(900.0, 800.0));
        let inner = draw_frame(&mut editor, pos2(650.0, 560.0), pos2(750.0, 660.0));
        let parent_of =
            |editor: &Editor, id: &NodeId| editor.document().get(id).unwrap().parent.clone();
        assert_eq!(parent_of(&editor, &outer), Some(NodeId::from("ab")));
        assert_eq!(parent_of(&editor, &middle), Some(outer.clone()));
        assert_eq!(parent_of(&editor, &inner), Some(middle.clone()));
        // Each box is given in the one that holds it.
        let l = layer(&editor, &middle);
        assert_eq!((l.x, l.y, l.width, l.height), (50.0, 50.0, 300.0, 300.0));
        let l = layer(&editor, &inner);
        assert_eq!((l.x, l.y, l.width, l.height), (50.0, 60.0, 100.0, 100.0));
        // On the canvas the innermost one is where it was drawn.
        let at = editor.box_of(&inner).unwrap().bounds();
        assert_eq!(
            at,
            Rect::from_min_max(pos2(650.0, 560.0), pos2(750.0, 660.0))
        );
        editor.document().validate().unwrap();
    }

    #[test]
    fn a_frame_is_not_drawn_into_a_locked_frame() {
        let mut editor = editor();
        let outer = draw_frame(&mut editor, pos2(550.0, 450.0), pos2(950.0, 850.0));
        editor
            .apply(
                "Lock",
                &[moshionly_core::Edit::set(
                    outer.clone(),
                    "locked",
                    serde_json::json!(true),
                )],
            )
            .unwrap();
        let drawn = draw_frame(&mut editor, pos2(600.0, 500.0), pos2(700.0, 600.0));
        assert_eq!(
            editor
                .document()
                .get(&drawn)
                .unwrap()
                .parent
                .as_ref()
                .unwrap(),
            &NodeId::from("ab"),
            "it goes into the scene instead"
        );
    }

    #[test]
    fn a_frame_off_every_scene_draws_nothing_and_says_where_frames_go() {
        let mut editor = editor();
        let before = editor.document().clone();
        let error = editor
            .begin_create(Tool::Frame, pos2(1050.0, 10.0), Modifiers::NONE, 1.0)
            .unwrap_err();
        assert_eq!(error, CreateError::FrameOutsideAScene);
        assert!(error.to_string().contains("Frames go inside a scene"));
        assert_eq!(editor.document().nodes().count(), before.nodes().count());
        assert_eq!(editor.undo_label(), None, "no undo step was made");
        // A click with the tool, which would place one, says the same.
        assert_eq!(
            editor
                .create_at(Tool::Frame, pos2(1050.0, 10.0))
                .unwrap_err(),
            CreateError::FrameOutsideAScene
        );
    }

    #[test]
    fn the_scene_tool_always_draws_a_top_level_scene_even_over_a_frame() {
        let mut editor = editor();
        let frame = draw_frame(&mut editor, pos2(550.0, 450.0), pos2(950.0, 850.0));
        let drag = editor
            .begin_create(Tool::Artboard, pos2(700.0, 600.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_create(&drag, pos2(720.0, 620.0), Modifiers::CTRL, 1.0)
            .unwrap();
        editor.end_create(&drag);
        let scene = editor.selection.single().unwrap().clone();
        let node = editor.document().get(&scene).unwrap();
        assert_eq!(node.node_type(), NodeType::Artboard);
        assert_eq!(node.parent, None, "scenes never nest");
        assert_ne!(scene, frame);
    }
    #[test]
    fn shapes_text_and_lines_drawn_over_a_frame_go_into_it_where_the_pointer_was() {
        let mut editor = editor();
        let frame = draw_frame(&mut editor, pos2(550.0, 450.0), pos2(950.0, 850.0));
        let parent_of =
            |editor: &Editor, id: &NodeId| editor.document().get(id).unwrap().parent.clone();
        for tool in [Tool::Rectangle, Tool::Ellipse, Tool::Star, Tool::Text] {
            let id = editor.create_at(tool, pos2(600.0, 500.0)).unwrap();
            assert_eq!(parent_of(&editor, &id), Some(frame.clone()), "{tool:?}");
            let l = layer(&editor, &id);
            assert_eq!(
                (l.x, l.y),
                (50.0, 50.0),
                "{tool:?} is in the frame's coordinates"
            );
        }
        // A drag, too: a rectangle from the pointer's corner to the other.
        let drag = editor
            .begin_create(Tool::Rectangle, pos2(650.0, 550.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_create(&drag, pos2(750.0, 650.0), Modifiers::CTRL, 1.0)
            .unwrap();
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        assert_eq!(parent_of(&editor, &id), Some(frame.clone()));
        let l = layer(&editor, &id);
        assert_eq!((l.x, l.y, l.width, l.height), (100.0, 100.0, 100.0, 100.0));
        // A line, by a click and by a drag, with its ends where they were drawn.
        for tool in [Tool::Line, Tool::Arrow] {
            let id = editor.create_at(tool, pos2(600.0, 500.0)).unwrap();
            assert_eq!(parent_of(&editor, &id), Some(frame.clone()), "{tool:?}");
            let ends = editor.line_ends(&id).unwrap();
            assert_eq!(ends.start, pos2(600.0, 500.0), "{tool:?}");
        }
        let drag = editor
            .begin_create(Tool::Line, pos2(700.0, 500.0), Modifiers::CTRL, 1.0)
            .unwrap();
        editor
            .drag_create(&drag, pos2(800.0, 560.0), Modifiers::CTRL, 1.0)
            .unwrap();
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        assert_eq!(parent_of(&editor, &id), Some(frame));
        let ends = editor.line_ends(&id).unwrap();
        assert_eq!(
            (ends.start, ends.end),
            (pos2(700.0, 500.0), pos2(800.0, 560.0))
        );
        editor.document().validate().unwrap();
    }

    #[test]
    fn a_shape_drawn_inside_a_moved_and_turned_frame_lands_where_the_pointer_was() {
        let mut editor = editor();
        let frame = draw_frame(&mut editor, pos2(550.0, 450.0), pos2(950.0, 850.0));
        editor
            .apply(
                "Turn",
                &[moshionly_core::Edit::set(
                    frame.clone(),
                    "rotation",
                    serde_json::json!(90),
                )],
            )
            .unwrap();
        let drag = editor
            .begin_create(Tool::Rectangle, pos2(700.0, 600.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_create(&drag, pos2(740.0, 640.0), Modifiers::CTRL, 1.0)
            .unwrap();
        editor.end_create(&drag);
        let id = editor.selection.single().unwrap().clone();
        assert_eq!(
            editor.document().get(&id).unwrap().parent.as_ref(),
            Some(&frame)
        );
        let at = editor.box_of(&id).unwrap().bounds();
        assert!(
            (at.min.x - 700.0).abs() < 0.01 && (at.min.y - 600.0).abs() < 0.01,
            "{at:?}"
        );
        assert!((at.width() - 40.0).abs() < 0.01, "{at:?}");
    }

    #[test]
    fn a_shape_drawn_beside_a_frame_still_goes_into_the_scene() {
        let mut editor = editor();
        let frame = draw_frame(&mut editor, pos2(550.0, 450.0), pos2(650.0, 550.0));
        let id = editor
            .create_at(Tool::Rectangle, pos2(800.0, 700.0))
            .unwrap();
        let parent = editor.document().get(&id).unwrap().parent.clone();
        assert_eq!(parent, Some(NodeId::from("ab")));
        assert_ne!(parent, Some(frame));
    }
}
