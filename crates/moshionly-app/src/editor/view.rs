//! Where things are on the canvas, and what a click there selects.
//!
//! The canvas uses world coordinates: an artboard sits at its own `x` and
//! `y`, and its layers are placed inside it. Layer boxes come from the
//! renderer's bounds in the scene the canvas shows, so a rotated layer has a
//! rotated box and text has the size it is drawn at.

use egui::{Modifiers, Pos2, Rect, Vec2, pos2, vec2};
use moshionly_core::eval::{inside_id, split_inside_id};
use moshionly_core::{Family, NodeId, NodeType, Point};

use super::Editor;
use super::selection::{self, Pick, Picked};
use crate::viewport::OrientedBox;

/// How far, in screen points, a click may miss a thin line and still hit it.
pub const HIT_REACH: f32 = 4.0;

/// A box from the four corners of a layer's box (top-left, top-right,
/// bottom-right, bottom-left before turning), moved by `origin`.
pub fn box_from_corners(corners: [Point; 4], origin: Pos2) -> OrientedBox {
    let at = |p: Point| origin + vec2(p.x as f32, p.y as f32);
    let [tl, tr, br, bl] = corners.map(at);
    let across = tr - tl;
    let down = bl - tl;
    OrientedBox {
        center: tl + (br - tl) / 2.0,
        size: vec2(across.length(), down.length()),
        rotation: across.y.atan2(across.x).to_degrees(),
    }
}

/// The rectangle that encloses every box.
pub fn union_of(boxes: impl IntoIterator<Item = OrientedBox>) -> Option<Rect> {
    boxes
        .into_iter()
        .map(|b| b.bounds())
        .reduce(|a, b| a.union(b))
}

impl Editor {
    /// An artboard's rectangle on the canvas.
    pub fn artboard_rect(&self, id: &NodeId) -> Option<Rect> {
        let node = self.document.get(id)?;
        if node.node_type() != NodeType::Artboard {
            return None;
        }
        let layer = node.layer()?;
        Some(Rect::from_min_size(
            pos2(layer.x as f32, layer.y as f32),
            vec2(layer.width as f32, layer.height as f32),
        ))
    }

    /// The frontmost artboard under a point.
    pub fn artboard_at(&self, world: Pos2) -> Option<NodeId> {
        self.document
            .artboards()
            .iter()
            .rev()
            .find(|id| self.artboard_rect(id).is_some_and(|r| r.contains(world)))
            .cloned()
    }

    /// The frame a frame drawn at `world` goes into: the one nested deepest
    /// of the frames in `scene` whose box, where it rests, holds the point
    /// (the frontmost of two at the same depth). `None` when no frame is
    /// there, and the new frame goes straight into the scene.
    ///
    /// A frame that is hidden or locked, or inside something that is, is not
    /// offered, and neither is one whose box is cut off at that spot by a
    /// clipping frame or group around it: the point must be inside every
    /// box that clips it.
    pub fn frame_at(&self, scene: &NodeId, world: Pos2) -> Option<NodeId> {
        let local = world - self.artboard_rect(scene)?.min;
        let point = Point::new(f64::from(local.x), f64::from(local.y));
        let holds = |id: &NodeId| -> bool {
            let (Some(layer), Some(transform)) = (
                self.document.get(id).and_then(|node| node.layer()),
                self.document.world_transform(id),
            ) else {
                return false;
            };
            transform.invert().is_some_and(|back| {
                let inside = back.apply(point);
                (0.0..=layer.width).contains(&inside.x) && (0.0..=layer.height).contains(&inside.y)
            })
        };
        let mut found: Option<(usize, NodeId)> = None;
        for (depth, node) in self.document.walk(scene, Family::Layer) {
            if node.node_type() != NodeType::Frame
                || !selection::is_pickable(&self.document, &node.id)
                || !holds(&node.id)
            {
                continue;
            }
            let cut_off = self.document.ancestors(&node.id).any(|above| {
                above.node_type() != NodeType::Artboard
                    && above.data.clips() == Some(true)
                    && !holds(&above.id)
            });
            if !cut_off && found.as_ref().is_none_or(|(deepest, _)| depth >= *deepest) {
                found = Some((depth, node.id.clone()));
            }
        }
        found.map(|(_, id)| id)
    }

    /// The artboard under a point, or when the point is off every artboard,
    /// the one nearest to it.
    pub fn artboard_near(&self, world: Pos2) -> Option<NodeId> {
        self.artboard_at(world).or_else(|| {
            self.document
                .artboards()
                .iter()
                .filter_map(|id| Some((id, self.artboard_rect(id)?.distance_to_pos(world))))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| id.clone())
        })
    }

    /// The scene a drag should move when it hits no layer: the unlocked
    /// scene under `world`, when it is selected or has no layers yet.
    ///
    /// `None` off every scene, on a locked one, and on a scene with layers
    /// that is not selected: there the drag draws a marquee, to select the
    /// layers it touches. Such a scene moves by its name above it, or once
    /// it is selected. Layers on top of it are still what
    /// [`layer_at`](Self::layer_at) returns; the caller asks this only when
    /// that finds nothing.
    pub fn scene_to_move(&self, world: Pos2) -> Option<NodeId> {
        let id = self.artboard_at(world)?;
        if selection::is_held(&self.document, &id) {
            return None;
        }
        let empty = self.document.children(&id, Family::Layer).is_empty();
        (empty || self.selection.contains(&id)).then_some(id)
    }

    /// The rectangle around every artboard, or `None` for a document
    /// without one.
    pub fn content_bounds(&self) -> Option<Rect> {
        self.document
            .artboards()
            .iter()
            .filter_map(|id| self.artboard_rect(id))
            .reduce(|a, b| a.union(b))
    }

    /// The box of a node on the canvas: an artboard's rectangle, or a
    /// layer's box as drawn now. A layer that is not drawn at this moment
    /// (hidden, or not yet faded in) gets its box at rest.
    pub fn box_of(&mut self, id: &NodeId) -> Option<OrientedBox> {
        if let Some(drawn) = self.drawn_box_of(id) {
            return Some(drawn);
        }
        // A layer inside a copy that is not drawn has no box of its own:
        // the main's box is not where this copy shows it.
        if self.selection.is_inside_layer(&self.document, id) {
            return None;
        }
        let artboard = self.document.artboard_of(id)?.id.clone();
        let origin = self.artboard_rect(&artboard)?.min;
        let node = self.document.get(id)?;
        let layer = node.layer()?;
        let transform = self.document.world_transform(id)?;
        let (w, h) = (layer.width, layer.height);
        let corners = [
            Point::new(0.0, 0.0),
            Point::new(w, 0.0),
            Point::new(w, h),
            Point::new(0.0, h),
        ]
        .map(|p| transform.apply(p));
        Some(box_from_corners(corners, origin))
    }

    /// The box of a node as the canvas shows it now: an artboard's
    /// rectangle, or the box a layer is drawn in. `None` for a layer that
    /// is not drawn at this moment, so that what cannot be seen is neither
    /// caught by a marquee nor snapped to.
    pub fn drawn_box_of(&mut self, id: &NodeId) -> Option<OrientedBox> {
        if let Some(rect) = self.artboard_rect(id) {
            return Some(OrientedBox::from_rect(rect));
        }
        let artboard = self.artboard_of_shown(id)?.id.clone();
        let origin = self.artboard_rect(&artboard)?.min;
        let scene = self.scene(&artboard)?;
        // A layer of the copy being gone into is told apart in its scene.
        let shown = match self.selection.inside() {
            Some(instance) if self.selection.is_inside_layer(&self.document, id) => {
                inside_id(instance, id)
            }
            _ => id.clone(),
        };
        let bounds = self.renderer.bounds_of(&scene, &shown)?;
        Some(box_from_corners(bounds.corners, origin))
    }

    /// Whether `id` is not drawn on the canvas for being hidden, or being
    /// inside a layer that is. A layer inside the copy being gone into is
    /// drawn or not by what the copy shows, which its box says.
    pub fn is_hidden_on_canvas(&self, id: &NodeId) -> bool {
        !self.selection.is_inside_layer(&self.document, id)
            && selection::is_hidden(&self.document, id)
    }

    /// The box the selection handles go on: the selected node's own box,
    /// or for several the rectangle around them all.
    pub fn selection_box(&mut self) -> Option<OrientedBox> {
        // A hidden layer stays selected, but it draws nothing on the canvas:
        // no outline and no handles until it is shown again.
        let ids: Vec<NodeId> = self
            .selection
            .ids()
            .iter()
            .filter(|id| !self.is_hidden_on_canvas(id))
            .cloned()
            .collect();
        match ids.as_slice() {
            [] => None,
            [only] => self.box_of(only),
            several => {
                let boxes: Vec<OrientedBox> =
                    several.iter().filter_map(|id| self.box_of(id)).collect();
                union_of(boxes).map(OrientedBox::from_rect)
            }
        }
    }

    /// The layer a click at `world` would select, and the copy of a
    /// component it is a layer of when the click is inside the one that is
    /// gone into. `zoom` sets how far a thin line may be missed.
    pub fn layer_at(&mut self, world: Pos2, pick: Pick, zoom: f32) -> Option<Picked> {
        let artboard = self.artboard_at(world)?;
        let origin = self.artboard_rect(&artboard)?.min;
        let scene = self.scene(&artboard)?;
        let local = world - origin;
        let point = Point::new(f64::from(local.x), f64::from(local.y));
        let reach = f64::from(HIT_REACH / zoom.max(1e-3));
        let hits = self.renderer.hit_test_within(&scene, point, reach);
        let selected = self.selection.ids().to_vec();
        let opened = self.selection.inside().cloned();
        hits.iter().find_map(|leaf| {
            // A layer inside the copy that is gone into: the click picks
            // among the layers of its main.
            if let (Some(instance), Some((from, layer))) = (&opened, split_inside_id(leaf))
                && &from == instance
            {
                let main = self.document.get(instance)?.component()?;
                return selection::pick_inside(&self.document, main, &layer, &selected, pick).map(
                    |id| Picked {
                        id,
                        inside: Some(instance.clone()),
                    },
                );
            }
            // What is selected inside a copy is not selected for the layers
            // outside it, where the main's layers are laid out again.
            let outside: &[NodeId] = if opened.is_some() { &[] } else { &selected };
            selection::pick(&self.document, leaf, outside, pick).map(Picked::plain)
        })
    }

    /// Updates the selection for a click at `world`: shift adds or removes,
    /// ⌘ picks the deepest layer. A click on an empty artboard selects it;
    /// elsewhere on nothing it clears the selection. A plain click on a
    /// layer is about that layer, even one already selected: it lets go of
    /// the selected actions.
    pub fn click(&mut self, world: Pos2, modifiers: Modifiers, zoom: f32) {
        let pick = if modifiers.command {
            Pick::Deep
        } else {
            Pick::Normal
        };
        let target = self.layer_at(world, pick, zoom).or_else(|| {
            // An artboard with nothing in it is picked by its inside.
            self.artboard_at(world)
                .filter(|id| {
                    self.document.children(id, Family::Layer).is_empty()
                        && !selection::is_held(&self.document, id)
                })
                .map(Picked::plain)
        });
        if let Some(artboard) = self.artboard_at(world) {
            self.artboard = Some(artboard);
        }
        match (target, modifiers.shift) {
            (Some(picked), true) => self.selection.toggle_picked(picked),
            (Some(picked), false) => {
                self.selection.select_picked(picked);
                self.actions.clear();
            }
            (None, true) => {}
            (None, false) => self.selection.clear(),
        }
    }

    /// Updates the selection for a double click at `world`: one level into
    /// the selected group. A double click on a copy of a component that is
    /// selected goes into it: the layer of its main under the pointer is
    /// selected, as a layer of this copy. Returns the text layer to edit
    /// when the double click lands on a text layer that was already
    /// selected.
    pub fn double_click(&mut self, world: Pos2, zoom: f32) -> Option<NodeId> {
        let before = self.selection.ids().to_vec();
        let was_inside = self.selection.inside().is_some();
        let target = self.layer_at(world, Pick::EnterGroup, zoom)?;
        if target.inside.is_none() && !was_inside {
            let is_instance = self
                .document
                .get(&target.id)
                .is_some_and(|node| node.node_type() == NodeType::Instance);
            // The copy was selected by the click that began the double
            // click: go into it.
            if is_instance
                && before.contains(&target.id)
                && self.enter_copy(&target.id, world, zoom)
            {
                return None;
            }
        }
        let is_text = target.inside.is_none()
            && self
                .document
                .get(&target.id)
                .is_some_and(|node| node.node_type() == NodeType::Text);
        if is_text && before.contains(&target.id) {
            return Some(target.id);
        }
        self.selection.select_picked(target);
        None
    }

    /// Goes into the copy `instance` and selects the layer of its main
    /// that is under `world` there. Returns whether there was one: when
    /// the pointer is on nothing but what the main draws itself (its
    /// background), the copy is not gone into.
    pub fn enter_copy(&mut self, instance: &NodeId, world: Pos2, zoom: f32) -> bool {
        let is_copy = self
            .document
            .get(instance)
            .is_some_and(|node| node.node_type() == NodeType::Instance);
        if !is_copy {
            return false;
        }
        let before = self.selection.clone();
        // The scene tells the layers inside the copy apart only once the
        // selection says it is gone into.
        self.selection.select_inside(instance.clone(), []);
        let found = self
            .layer_at(world, Pick::Normal, zoom)
            .filter(|picked| picked.inside.as_ref() == Some(instance));
        match found {
            Some(picked) => {
                self.selection.select_picked(picked);
                self.actions.clear();
                true
            }
            None => {
                self.selection = before;
                false
            }
        }
    }

    /// The layers a marquee over `rect` catches: the top-level layers of
    /// every artboard it touches whose boxes it touches. Artboards the
    /// marquee encloses entirely are caught instead, when there are any.
    pub fn marquee_hits(&mut self, rect: Rect) -> Vec<NodeId> {
        let artboards: Vec<NodeId> = self.document.artboards().to_vec();
        let enclosed: Vec<NodeId> = artboards
            .iter()
            .filter(|id| {
                self.artboard_rect(id)
                    .is_some_and(|r| rect.contains_rect(r))
            })
            .cloned()
            .collect();
        if !enclosed.is_empty() {
            return enclosed;
        }
        let mut hits = Vec::new();
        for artboard in artboards {
            if !self
                .artboard_rect(&artboard)
                .is_some_and(|r| r.intersects(rect))
            {
                continue;
            }
            for id in selection::marquee_candidates(&self.document, &artboard) {
                if self.drawn_box_of(&id).is_some_and(|b| touches(&b, rect)) {
                    hits.push(id);
                }
            }
        }
        hits
    }

    /// The layer the pointer is over, as a click would pick it, for the
    /// hover outline.
    pub fn update_hover(&mut self, world: Option<Pos2>, zoom: f32) {
        self.hover = world
            .and_then(|world| self.layer_at(world, Pick::Normal, zoom))
            .map(|picked| picked.id);
    }
}

/// Whether an oriented box and an upright rectangle overlap.
fn touches(b: &OrientedBox, rect: Rect) -> bool {
    if !b.bounds().intersects(rect) {
        return false;
    }
    if b.rotation.rem_euclid(90.0) == 0.0 {
        return true;
    }
    // Separating axes: the rectangle's (done above) and the box's own.
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    let half = b.size / 2.0;
    let locals: Vec<Vec2> = corners.iter().map(|c| b.to_local(*c)).collect();
    let outside = |axis: fn(&Vec2) -> f32, extent: f32| {
        locals.iter().all(|p| axis(p) > extent) || locals.iter().all(|p| axis(p) < -extent)
    };
    !(outside(|p| p.x, half.x) || outside(|p| p.y, half.y))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use moshionly_agent::{Session, SessionHandle};
    use moshionly_core::io;
    use moshionly_render::{AssetLoader, FontLibrary, Renderer};

    use super::*;

    /// Two artboards side by side. The first holds a card group with a
    /// background and a dot, a rect turned by 45° and a small loose rect.
    pub(crate) fn editor() -> Editor {
        let document = io::parse(
            r##"{"format":"moshionly","version":1,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000,"fill":"#FFFFFF"},
            {"id":"card","parent":"ab","index":"a0","type":"group","x":100,"y":100,"width":400,"height":300},
            {"id":"bg","parent":"card","index":"a0","type":"rect","width":400,"height":300,"fill":"#EEEEEE"},
            {"id":"dot","parent":"card","index":"a1","type":"ellipse","x":20,"y":20,"width":50,"height":50,"fill":"#FF0000"},
            {"id":"turned","parent":"ab","index":"a1","type":"rect","x":600,"y":600,"width":200,"height":100,"rotation":45,"fill":"#00FF00"},
            {"id":"loose","parent":"ab","index":"a2","type":"rect","x":700,"y":100,"width":50,"height":50,"fill":"#0000FF"},
            {"id":"ab2","parent":null,"index":"a1","type":"artboard","x":1100,"width":500,"height":500}
            ]}"##,
        )
        .unwrap();
        let session = SessionHandle::new(Session::new(document));
        Editor::new(
            session,
            Renderer::new(FontLibrary::bundled(), AssetLoader::default()),
        )
    }

    /// One artboard with a card component (a title and a red bar along its
    /// bottom edge, nothing behind them) at (100, 100), and a copy of the
    /// card at (500, 100). The bar of the copy is at world (500, 180) to
    /// (700, 200).
    pub(crate) fn editor_with_a_copy() -> Editor {
        let document = io::parse(
            r##"{"format":"moshionly","version":6,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000,"fill":"#FFFFFF"},
            {"id":"main","parent":"ab","index":"a0","type":"component","name":"Card","x":100,"y":100,"width":200,"height":100},
            {"id":"title","parent":"main","index":"a0","type":"text","x":10,"y":10,"width":100,"height":30,"content":"Buy","font_size":24,"fill":"#000000"},
            {"id":"bar","parent":"main","index":"a1","type":"rect","x":0,"y":80,"width":200,"height":20,"fill":"#FF0000"},
            {"id":"copy","parent":"ab","index":"a1","type":"instance","component":"main","x":500,"y":100,"width":200,"height":100}
            ]}"##,
        )
        .unwrap();
        let session = SessionHandle::new(Session::new(document));
        Editor::new(
            session,
            Renderer::new(FontLibrary::bundled(), AssetLoader::default()),
        )
    }

    fn id(text: &str) -> NodeId {
        NodeId::from(text)
    }

    #[test]
    fn the_frame_under_a_point_is_the_deepest_one_that_is_not_cut_off() {
        let document = io::parse(
            r##"{"format":"moshionly","version":6,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000},
            {"id":"a","parent":"ab","index":"a0","type":"frame","x":0,"y":0,"width":100,"height":100},
            {"id":"b","parent":"a","index":"a0","type":"frame","x":50,"y":50,"width":100,"height":100},
            {"id":"loose","parent":"ab","index":"a1","type":"frame","x":300,"y":0,"width":100,"height":100,"clip":false},
            {"id":"c","parent":"loose","index":"a0","type":"frame","x":80,"y":0,"width":100,"height":100}
            ]}"##,
        )
        .unwrap();
        let session = SessionHandle::new(Session::new(document));
        let editor = Editor::new(
            session,
            Renderer::new(FontLibrary::bundled(), AssetLoader::default()),
        );
        let scene = id("ab");
        assert_eq!(editor.frame_at(&scene, pos2(20.0, 20.0)), Some(id("a")));
        assert_eq!(
            editor.frame_at(&scene, pos2(75.0, 75.0)),
            Some(id("b")),
            "the one nested deeper wins"
        );
        assert_eq!(
            editor.frame_at(&scene, pos2(130.0, 130.0)),
            None,
            "b reaches there but a, which clips it, does not"
        );
        assert_eq!(editor.frame_at(&scene, pos2(500.0, 500.0)), None);
        assert_eq!(
            editor.frame_at(&scene, pos2(420.0, 50.0)),
            Some(id("c")),
            "past the edge of a frame that does not clip"
        );
    }

    #[test]
    fn boxes_come_from_where_layers_are_drawn() {
        let mut editor = editor();
        let card = editor.box_of(&id("card")).unwrap();
        assert_eq!(
            card.bounds(),
            Rect::from_min_size(pos2(100.0, 100.0), vec2(400.0, 300.0))
        );
        let dot = editor.box_of(&id("dot")).unwrap();
        assert!((dot.center - pos2(145.0, 145.0)).length() < 0.01);
        let turned = editor.box_of(&id("turned")).unwrap();
        assert!((turned.rotation - 45.0).abs() < 0.01);
        assert!((turned.size - vec2(200.0, 100.0)).length() < 0.01);
        assert!((turned.center - pos2(700.0, 650.0)).length() < 0.01);
        // Artboards are their rectangles, wherever they are on the canvas.
        let second = editor.box_of(&id("ab2")).unwrap();
        assert_eq!(second.bounds().min, pos2(1100.0, 0.0));
        assert_eq!(editor.artboard_at(pos2(1200.0, 10.0)), Some(id("ab2")));
        assert_eq!(editor.artboard_at(pos2(1050.0, 10.0)), None);
        // Dragging the body of an empty scene targets it. One with layers
        // only once it is selected; until then the drag draws a marquee.
        // The gap between scenes targets nothing.
        assert_eq!(editor.scene_to_move(pos2(1300.0, 200.0)), Some(id("ab2")));
        assert_eq!(editor.scene_to_move(pos2(50.0, 50.0)), None);
        editor.selection.select(id("loose"));
        assert_eq!(editor.scene_to_move(pos2(50.0, 50.0)), None);
        editor.selection.select(id("ab"));
        assert_eq!(editor.scene_to_move(pos2(50.0, 50.0)), Some(id("ab")));
        assert_eq!(editor.scene_to_move(pos2(1050.0, 10.0)), None);
        assert_eq!(
            editor.content_bounds(),
            Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1600.0, 1000.0)))
        );
    }

    #[test]
    fn a_hidden_layer_still_has_its_box_at_rest() {
        let mut editor = editor();
        editor
            .apply(
                "Hide",
                &[moshionly_core::Edit::set("loose", "hidden", true)],
            )
            .unwrap();
        let loose = editor.box_of(&id("loose")).unwrap();
        assert_eq!(
            loose.bounds(),
            Rect::from_min_size(pos2(700.0, 100.0), vec2(50.0, 50.0))
        );
    }

    #[test]
    fn a_marquee_does_not_catch_what_is_not_drawn() {
        let mut editor = editor();
        editor
            .apply(
                "Hide",
                &[moshionly_core::Edit::set("loose", "hidden", true)],
            )
            .unwrap();
        let over = Rect::from_min_max(pos2(690.0, 90.0), pos2(760.0, 160.0));
        assert!(editor.marquee_hits(over).is_empty());
        assert_eq!(editor.drawn_box_of(&id("loose")), None);
        assert!(editor.drawn_box_of(&id("card")).is_some());
    }

    #[test]
    fn clicks_select_by_what_is_drawn() {
        let mut editor = editor();
        let none = Modifiers::NONE;
        editor.click(pos2(140.0, 140.0), none, 1.0);
        assert_eq!(editor.selection.ids(), [id("card")]);
        // A double click goes into the card.
        assert_eq!(editor.double_click(pos2(140.0, 140.0), 1.0), None);
        assert_eq!(editor.selection.ids(), [id("dot")]);
        // ⌘ picks the deepest layer straight away.
        editor.click(pos2(300.0, 300.0), Modifiers::COMMAND, 1.0);
        assert_eq!(editor.selection.ids(), [id("bg")]);
        // Shift adds and removes.
        editor.click(pos2(720.0, 120.0), Modifiers::SHIFT, 1.0);
        assert_eq!(editor.selection.ids(), [id("bg"), id("loose")]);
        editor.click(pos2(720.0, 120.0), Modifiers::SHIFT, 1.0);
        assert_eq!(editor.selection.ids(), [id("bg")]);
        // The corner of the turned rect's bounding box is not the rect.
        editor.click(pos2(600.0, 550.0), none, 1.0);
        assert!(editor.selection.is_empty());
        editor.click(pos2(700.0, 650.0), none, 1.0);
        assert_eq!(editor.selection.ids(), [id("turned")]);
        // Off every artboard, nothing.
        editor.click(pos2(1050.0, 500.0), none, 1.0);
        assert!(editor.selection.is_empty());
    }

    #[test]
    fn a_plain_click_on_a_layer_lets_go_of_the_selected_actions() {
        let mut editor = editor();
        editor.selection.select(id("loose"));
        let fade = editor.add_actions(NodeType::FadeIn, 0.0).unwrap();
        assert_eq!(editor.actions(), fade.as_slice());
        // Shift adds and removes layers; the actions stay.
        editor.click(pos2(700.0, 650.0), Modifiers::SHIFT, 1.0);
        editor.click(pos2(700.0, 650.0), Modifiers::SHIFT, 1.0);
        assert_eq!(editor.selection.ids(), [id("loose")]);
        assert_eq!(editor.actions(), fade.as_slice());
        // A plain click on the layer, though it is selected already, is
        // about the layer.
        editor.click(pos2(720.0, 120.0), Modifiers::NONE, 1.0);
        assert_eq!(editor.selection.ids(), [id("loose")]);
        assert!(editor.actions().is_empty());
    }

    #[test]
    fn an_empty_artboard_is_selected_by_its_inside() {
        let mut editor = editor();
        editor.click(pos2(1300.0, 200.0), Modifiers::NONE, 1.0);
        assert_eq!(editor.selection.ids(), [id("ab2")]);
        assert_eq!(editor.artboard(), Some(&id("ab2")));
        // An artboard with layers is not: a click on its empty part clears.
        editor.click(pos2(900.0, 300.0), Modifiers::NONE, 1.0);
        assert!(editor.selection.is_empty());
        assert_eq!(editor.artboard(), Some(&id("ab")));
        // Nor is a locked one.
        editor
            .apply("Lock", &[moshionly_core::Edit::set("ab2", "locked", true)])
            .unwrap();
        editor.click(pos2(1300.0, 200.0), Modifiers::NONE, 1.0);
        assert!(editor.selection.is_empty());
        assert_eq!(editor.scene_to_move(pos2(1300.0, 200.0)), None);
    }

    #[test]
    fn a_double_click_on_selected_text_asks_to_edit_it() {
        let mut editor = editor();
        let artboard = id("ab");
        let mut text = moshionly_core::build::default_layer(NodeType::Text).unwrap();
        if let moshionly_core::model::NodeData::Text(t) = &mut text {
            t.layer.x = 300.0;
            t.layer.y = 800.0;
        }
        let (text_id, edits) =
            moshionly_core::build::add_layer(editor.document(), &artboard, text).unwrap();
        editor.apply("Add text", &edits).unwrap();
        let center = editor.box_of(&text_id).unwrap().center;
        editor.click(center, Modifiers::NONE, 1.0);
        assert_eq!(editor.selection.ids(), std::slice::from_ref(&text_id));
        assert_eq!(editor.double_click(center, 1.0), Some(text_id));
    }

    #[test]
    fn a_marquee_catches_the_top_level_layers_it_touches() {
        let mut editor = editor();
        let rect = Rect::from_min_max(pos2(450.0, 50.0), pos2(720.0, 120.0));
        assert_eq!(editor.marquee_hits(rect), [id("loose"), id("card")]);
        // The turned rect is caught by its real outline, not its bounds.
        let corner = Rect::from_min_max(pos2(594.0, 544.0), pos2(610.0, 556.0));
        assert!(editor.marquee_hits(corner).is_empty());
        let through = Rect::from_min_max(pos2(690.0, 640.0), pos2(710.0, 660.0));
        assert_eq!(editor.marquee_hits(through), [id("turned")]);
        // An artboard inside the marquee wins.
        let all = Rect::from_min_max(pos2(1050.0, -50.0), pos2(1700.0, 600.0));
        assert_eq!(editor.marquee_hits(all), [id("ab2")]);
    }

    #[test]
    fn the_selection_box_surrounds_several_layers() {
        let mut editor = editor();
        editor.selection.set([id("card"), id("loose")]);
        let b = editor.selection_box().unwrap();
        assert_eq!(b.rotation, 0.0);
        assert_eq!(
            b.bounds(),
            Rect::from_min_max(pos2(100.0, 100.0), pos2(750.0, 400.0))
        );
        editor.update_hover(Some(pos2(720.0, 120.0)), 1.0);
        assert_eq!(editor.hover, Some(id("loose")));
        editor.update_hover(None, 1.0);
        assert_eq!(editor.hover, None);
        let _ = Arc::clone(editor.document());
    }

    #[test]
    fn a_double_click_on_a_selected_copy_goes_into_it_and_selects_the_layer_there() {
        let mut editor = editor_with_a_copy();
        let on_the_bar = pos2(600.0, 190.0);
        editor.click(on_the_bar, Modifiers::NONE, 1.0);
        assert_eq!(editor.selection.ids(), [id("copy")]);
        assert_eq!(editor.selection.inside(), None);
        assert_eq!(editor.double_click(on_the_bar, 1.0), None);
        assert_eq!(editor.selection.ids(), [id("bar")]);
        assert_eq!(editor.selection.inside(), Some(&id("copy")));
        // The layer's box is where the copy draws it, not where the main
        // draws it.
        let bar = editor.box_of(&id("bar")).unwrap();
        assert_eq!(
            bar.bounds(),
            Rect::from_min_size(pos2(500.0, 180.0), vec2(200.0, 20.0))
        );
        assert_eq!(editor.selection_box().unwrap().bounds(), bar.bounds());
        // The canvas is the one of the artboard the copy is on.
        assert_eq!(editor.artboard(), Some(&id("ab")));
    }

    #[test]
    fn a_double_click_off_the_layers_of_a_copy_does_not_go_into_it() {
        let mut editor = editor_with_a_copy();
        // Inside the copy's box, on nothing the main draws.
        let on_nothing = pos2(680.0, 130.0);
        editor.click(pos2(600.0, 190.0), Modifiers::NONE, 1.0);
        assert_eq!(editor.double_click(on_nothing, 1.0), None);
        assert_eq!(editor.selection.inside(), None);
        // A copy that is not selected is selected, not gone into, by a
        // double click.
        editor.selection.clear();
        assert_eq!(editor.double_click(pos2(600.0, 190.0), 1.0), None);
        assert_eq!(editor.selection.ids(), [id("copy")]);
        assert_eq!(editor.selection.inside(), None);
    }

    #[test]
    fn clicks_inside_a_copy_pick_its_layers_and_a_click_outside_leaves_it() {
        let mut editor = editor_with_a_copy();
        editor.click(pos2(600.0, 190.0), Modifiers::NONE, 1.0);
        editor.double_click(pos2(600.0, 190.0), 1.0);
        // The title of the copy, then back to the bar.
        editor.click(pos2(520.0, 120.0), Modifiers::NONE, 1.0);
        assert_eq!(editor.selection.ids(), [id("title")]);
        assert_eq!(editor.selection.inside(), Some(&id("copy")));
        editor.click(pos2(600.0, 190.0), Modifiers::SHIFT, 1.0);
        assert_eq!(editor.selection.ids(), [id("title"), id("bar")]);
        // The main's own layers, drawn elsewhere, are not the copy's.
        editor.click(pos2(200.0, 190.0), Modifiers::NONE, 1.0);
        assert_eq!(editor.selection.inside(), None);
        assert_eq!(editor.selection.ids(), [id("main")]);
        // Going in again and clicking on nothing lets the selection go.
        editor.click(pos2(600.0, 190.0), Modifiers::NONE, 1.0);
        editor.double_click(pos2(600.0, 190.0), 1.0);
        editor.click(pos2(900.0, 900.0), Modifiers::NONE, 1.0);
        assert!(editor.selection.is_empty());
        assert_eq!(editor.selection.inside(), None);
    }

    #[test]
    fn the_scene_tells_the_layers_of_the_copy_being_gone_into_apart() {
        let mut editor = editor_with_a_copy();
        let artboard = id("ab");
        let outside = editor.scene(&artboard).unwrap();
        editor.selection.select_inside(id("copy"), [id("bar")]);
        let inside = editor.scene(&artboard).unwrap();
        assert!(!Arc::ptr_eq(&outside, &inside), "evaluated again");
        assert!(
            Arc::ptr_eq(&inside, &editor.scene(&artboard).unwrap()),
            "cached"
        );
        editor.selection.clear();
        let left = editor.scene(&artboard).unwrap();
        assert!(!Arc::ptr_eq(&inside, &left), "evaluated again once left");
        assert!(Arc::ptr_eq(&left, &editor.scene(&artboard).unwrap()));
    }
}
