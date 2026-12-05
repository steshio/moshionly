//! Guides: lines pulled out of the rulers, kept with their scene.
//!
//! A guide is a [`Guide`] in the list of a scene (see the file format): a
//! direction and a distance from the scene's top-left corner. Pulling one
//! out of a ruler, moving one and taking one away are each one undo step,
//! and a drag is a gesture, so however long it takes it is a single step.
//!
//! While a guide is dragged it snaps to the edges and centres of its scene
//! and of the layers in it, like a layer does (Ctrl skips that), and its
//! distance from the scene's edges is shown.

use std::collections::HashMap;

use egui::{Modifiers, Pos2, Rect, pos2};
use moshionly_core::model::{Guide, GuideAxis, MAX_GUIDES, NodeData};
use moshionly_core::{Edit, EditError, Family, NodeId};
use serde_json::Value;

use super::Editor;
use super::drag::{SNAP_DISTANCE, snaps};
use super::inspect::tidy;
use super::snap::{SnapTargets, snap_point};
use crate::viewport::{GuideLine, Measurement};
use crate::widgets::numeric::format_value;

/// One guide of one scene: the scene, and its place in the scene's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideRef {
    /// The scene the guide belongs to.
    pub scene: NodeId,
    /// Its place in the scene's list of guides.
    pub index: usize,
}

/// A drag of a guide in progress, from a ruler or from the guide itself.
#[derive(Clone, Debug)]
pub struct GuideDrag {
    /// The guide being moved, or `None` for a new one pulled out of a ruler.
    guide: Option<GuideRef>,
    /// Which way it runs.
    axis: GuideAxis,
    /// The guides of every scene the drag has touched, as they were when it
    /// began.
    start: HashMap<NodeId, Vec<Guide>>,
    /// What the guide snaps to, for each scene the drag has been over.
    targets: HashMap<NodeId, SnapTargets>,
    /// Where the guide is now, or `None` while it is taken off.
    placed: Option<GuideRef>,
    /// The scene was full: there was no room for a new guide.
    full: bool,
}

impl GuideDrag {
    /// Whether the drag found its scene full of guides, so that a new one
    /// could not be made.
    pub fn found_full(&self) -> bool {
        self.full
    }

    /// Whether the drag took an existing guide off, so that letting go
    /// removes it and the guides after it move up one place.
    pub fn removes_a_guide(&self) -> bool {
        self.guide.is_some() && self.placed.is_none()
    }
}

/// What a step of a guide drag shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuideFeedback {
    /// The distances from the scene's edges.
    pub measurements: Vec<Measurement>,
}

/// The edit that makes `guides` the guides of `scene`: none at all takes
/// the field away.
fn set_guides(scene: &NodeId, guides: &[Guide]) -> Edit {
    let value = if guides.is_empty() {
        Value::Null
    } else {
        serde_json::to_value(guides).unwrap_or(Value::Null)
    };
    Edit::set(scene.clone(), "guides", value)
}

impl Editor {
    /// The guides of `scene`: none for anything that is not a scene.
    pub fn guides_of(&self, scene: &NodeId) -> &[Guide] {
        match self.document.get(scene).map(|node| &node.data) {
            Some(NodeData::Artboard(artboard)) => &artboard.guides,
            _ => &[],
        }
    }

    /// The guide `guide` names, if it is still there.
    pub fn guide(&self, guide: &GuideRef) -> Option<Guide> {
        self.guides_of(&guide.scene).get(guide.index).copied()
    }

    /// Whether the scene being worked on has guides.
    pub fn current_scene_has_guides(&self) -> bool {
        self.artboard
            .as_ref()
            .is_some_and(|scene| !self.guides_of(scene).is_empty())
    }

    /// Every guide of every scene as the canvas draws it, each with the
    /// name of the guide it is. `selected` is drawn as selected.
    pub fn guide_lines(&self, selected: Option<&GuideRef>) -> Vec<(GuideRef, GuideLine)> {
        let mut lines = Vec::new();
        for scene in self.document.artboards() {
            let Some(rect) = self.artboard_rect(scene) else {
                continue;
            };
            for (index, guide) in self.guides_of(scene).iter().enumerate() {
                let reference = GuideRef {
                    scene: scene.clone(),
                    index,
                };
                let line = GuideLine {
                    axis: guide.axis,
                    at: guide_world(rect, guide),
                    span: match guide.axis {
                        GuideAxis::Vertical => [rect.top(), rect.bottom()],
                        GuideAxis::Horizontal => [rect.left(), rect.right()],
                    },
                    selected: selected == Some(&reference),
                };
                lines.push((reference, line));
            }
        }
        lines
    }

    /// Where a guide of a scene is on the canvas, in world coordinates.
    pub fn guide_world(&self, guide: &GuideRef) -> Option<f32> {
        let rect = self.artboard_rect(&guide.scene)?;
        Some(guide_world(rect, &self.guide(guide)?))
    }

    /// Adds the guides of `scene` to what a layer snaps to, unless they are
    /// hidden: a line that cannot be seen would only be in the way.
    pub(super) fn add_guide_targets(&self, targets: &mut SnapTargets, scene: &NodeId) {
        if !self.guides_shown {
            return;
        }
        if let Some(rect) = self.artboard_rect(scene) {
            targets.add_guides(rect, self.guides_of(scene));
        }
    }

    /// What a guide dragged in `scene` snaps to: the scene's edges and
    /// centre, and the edges and centres of what is drawn in it.
    fn guide_targets(&mut self, scene: &NodeId) -> SnapTargets {
        let mut rects: Vec<Rect> = self.artboard_rect(scene).into_iter().collect();
        let layers: Vec<NodeId> = self
            .document
            .walk(scene, Family::Layer)
            .map(|(_, node)| node.id.clone())
            .collect();
        for id in layers {
            if let Some(drawn) = self.drawn_box_of(&id) {
                rects.push(drawn.bounds());
            }
        }
        SnapTargets::from_rects(rects)
    }

    /// Starts dragging `guide`, or a new guide of direction `axis` when
    /// there is none. Opens the gesture that [`end_guide`](Self::end_guide)
    /// closes.
    pub fn begin_guide(&mut self, guide: Option<GuideRef>, axis: GuideAxis) -> GuideDrag {
        self.begin_gesture(if guide.is_some() {
            "Move guide"
        } else {
            "Add guide"
        });
        let mut start = HashMap::new();
        if let Some(guide) = &guide {
            start.insert(guide.scene.clone(), self.guides_of(&guide.scene).to_vec());
        }
        GuideDrag {
            placed: guide.clone(),
            guide,
            axis,
            start,
            targets: HashMap::new(),
            full: false,
        }
    }

    /// Carries a guide drag on to `world`. With `off`, the pointer is on a
    /// ruler or off the canvas and the guide is taken away until it comes
    /// back. A new guide goes into the scene under the pointer, or into the
    /// one being worked on when the pointer is not over one.
    pub fn drag_guide(
        &mut self,
        drag: &mut GuideDrag,
        world: Pos2,
        modifiers: Modifiers,
        zoom: f32,
        off: bool,
    ) -> Result<GuideFeedback, EditError> {
        let scene = match &drag.guide {
            Some(guide) => Some(guide.scene.clone()),
            None => self.artboard_at(world).or_else(|| self.artboard.clone()),
        };
        let rect = scene.as_ref().and_then(|scene| self.artboard_rect(scene));
        let (Some(scene), Some(rect)) = (scene, rect) else {
            drag.placed = None;
            return Ok(GuideFeedback::default());
        };
        if !drag.start.contains_key(&scene) {
            drag.start
                .insert(scene.clone(), self.guides_of(&scene).to_vec());
        }

        let mut feedback = GuideFeedback::default();
        let mut position = None;
        if !off {
            let across = |p: Pos2| match drag.axis {
                GuideAxis::Vertical => p.x,
                GuideAxis::Horizontal => p.y,
            };
            let mut at = across(world);
            let mut snapped = false;
            if snaps(modifiers) {
                if !drag.targets.contains_key(&scene) {
                    let targets = self.guide_targets(&scene);
                    drag.targets.insert(scene.clone(), targets);
                }
                let targets = &drag.targets[&scene];
                let vertical = drag.axis == GuideAxis::Vertical;
                let hit = snap_point(
                    world,
                    targets,
                    SNAP_DISTANCE / zoom.max(1e-3),
                    vertical,
                    !vertical,
                );
                snapped = hit.offset != egui::Vec2::ZERO;
                at = across(world + hit.offset);
            }
            let local = f64::from(at) - f64::from(across(rect.min));
            // Whole pixels, unless it snapped to something that is not.
            let local = if snapped { tidy(local) } else { local.round() };
            position = Some(local);
            feedback.measurements = measure(rect, drag.axis, local, world);
        }

        // What each scene touched by the drag should hold now.
        let mut wanted: Vec<(NodeId, Vec<Guide>)> = Vec::new();
        for (id, list) in &drag.start {
            let mut list = list.clone();
            if *id == scene {
                match (&drag.guide, position) {
                    (Some(guide), Some(local)) => list[guide.index].position = local,
                    (Some(guide), None) => {
                        list.remove(guide.index);
                    }
                    (None, Some(local)) if list.len() < MAX_GUIDES => {
                        list.push(Guide {
                            axis: drag.axis,
                            position: local,
                        });
                    }
                    (None, Some(_)) => drag.full = true,
                    (None, None) => {}
                }
            }
            wanted.push((id.clone(), list));
        }
        let mut edits = Vec::new();
        for (id, list) in &wanted {
            if self.guides_of(id) != list.as_slice() {
                edits.push(set_guides(id, list));
            }
        }
        self.apply("Move guide", &edits)?;

        drag.placed = match (&drag.guide, position) {
            (Some(guide), Some(_)) => Some(guide.clone()),
            (None, Some(_)) => wanted
                .iter()
                .find(|(id, _)| *id == scene)
                .filter(|(_, list)| list.len() > drag.start[&scene].len())
                .map(|(_, list)| GuideRef {
                    scene: scene.clone(),
                    index: list.len() - 1,
                }),
            (_, None) => None,
        };
        if drag.placed.is_none() {
            feedback.measurements.clear();
        }
        Ok(feedback)
    }

    /// Ends a guide drag. A guide that was moved or made stays, and the drag
    /// is one undo step. One taken off (let go on a ruler) is removed as a
    /// step of its own, and a new one let go there is not made at all.
    /// Returns whether anything changed.
    pub fn end_guide(&mut self, drag: GuideDrag) -> bool {
        match (&drag.guide, &drag.placed) {
            (Some(guide), None) => {
                let _ = self.cancel_gesture();
                self.remove_guide(guide).unwrap_or(false)
            }
            (None, None) => {
                let _ = self.cancel_gesture();
                false
            }
            (_, Some(_)) => {
                let unchanged = drag
                    .start
                    .iter()
                    .all(|(id, list)| self.guides_of(id) == list.as_slice());
                if unchanged && self.cancel_gesture().is_ok() {
                    return false;
                }
                self.commit_gesture();
                true
            }
        }
    }

    /// Removes a guide as one undo step. Returns whether it was there.
    pub fn remove_guide(&mut self, guide: &GuideRef) -> Result<bool, EditError> {
        let mut list = self.guides_of(&guide.scene).to_vec();
        if guide.index >= list.len() {
            return Ok(false);
        }
        list.remove(guide.index);
        self.apply("Remove guide", &[set_guides(&guide.scene, &list)])
    }

    /// Removes every guide of `scene` as one undo step.
    pub fn clear_guides(&mut self, scene: &NodeId) -> Result<bool, EditError> {
        if self.guides_of(scene).is_empty() {
            return Ok(false);
        }
        self.apply("Clear guides", &[set_guides(scene, &[])])
    }
}

/// Where a guide of a scene drawn at `rect` is on the canvas.
fn guide_world(rect: Rect, guide: &Guide) -> f32 {
    match guide.axis {
        GuideAxis::Vertical => rect.left() + guide.position as f32,
        GuideAxis::Horizontal => rect.top() + guide.position as f32,
    }
}

/// The two distances shown while a guide is dragged: from the scene's edge
/// to the guide and from the guide to the opposite edge, drawn across the
/// scene beside the pointer.
fn measure(scene: Rect, axis: GuideAxis, position: f64, pointer: Pos2) -> Vec<Measurement> {
    let position = position as f32;
    let (near, far, size) = match axis {
        GuideAxis::Vertical => (scene.left(), scene.right(), scene.width()),
        GuideAxis::Horizontal => (scene.top(), scene.bottom(), scene.height()),
    };
    let at = near + position;
    let label = |distance: f32| format_value(tidy(f64::from(distance)), 2);
    // Along the guide, where the pointer is, kept inside the scene.
    let (low, high) = match axis {
        GuideAxis::Vertical => (scene.top(), scene.bottom()),
        GuideAxis::Horizontal => (scene.left(), scene.right()),
    };
    let along = match axis {
        GuideAxis::Vertical => pointer.y,
        GuideAxis::Horizontal => pointer.x,
    }
    .clamp(low, high);
    let point = |across: f32| match axis {
        GuideAxis::Vertical => pos2(across, along),
        GuideAxis::Horizontal => pos2(along, across),
    };
    vec![
        Measurement {
            from: point(near),
            to: point(at),
            label: label(position),
        },
        Measurement {
            from: point(at),
            to: point(far),
            label: label(size - position),
        },
    ]
}

#[cfg(test)]
mod tests {
    use egui::{Modifiers, pos2};

    use super::super::view::tests::editor;
    use super::*;

    fn id(text: &str) -> NodeId {
        NodeId::from(text)
    }

    fn guides(editor: &Editor, scene: &str) -> Vec<(GuideAxis, f64)> {
        editor
            .guides_of(&id(scene))
            .iter()
            .map(|guide| (guide.axis, guide.position))
            .collect()
    }

    /// Pulls a guide out of a ruler to `to` and lets go, as the shell does.
    fn pull_out(editor: &mut Editor, axis: GuideAxis, to: Pos2, modifiers: Modifiers) -> bool {
        let mut drag = editor.begin_guide(None, axis);
        editor
            .drag_guide(&mut drag, to, modifiers, 1.0, false)
            .unwrap();
        editor.end_guide(drag)
    }

    #[test]
    fn a_guide_pulled_out_of_a_ruler_goes_into_the_scene_under_the_pointer() {
        let mut editor = editor();
        // The second scene starts at x 1100.
        assert!(pull_out(
            &mut editor,
            GuideAxis::Vertical,
            pos2(1250.0, 200.0),
            Modifiers::CTRL
        ));
        assert_eq!(guides(&editor, "ab2"), [(GuideAxis::Vertical, 150.0)]);
        assert!(guides(&editor, "ab").is_empty());
        // One step: undoing it takes the guide away.
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Add guide"));
        editor.undo().unwrap();
        assert!(guides(&editor, "ab2").is_empty());
        editor.redo().unwrap();
        assert_eq!(guides(&editor, "ab2"), [(GuideAxis::Vertical, 150.0)]);
    }

    #[test]
    fn off_every_scene_a_guide_goes_into_the_scene_being_worked_on() {
        let mut editor = editor();
        editor.set_artboard(Some(id("ab2")));
        // Between the scenes, and above them.
        assert!(pull_out(
            &mut editor,
            GuideAxis::Horizontal,
            pos2(1050.0, -40.0),
            Modifiers::CTRL
        ));
        assert_eq!(guides(&editor, "ab2"), [(GuideAxis::Horizontal, -40.0)]);
    }

    #[test]
    fn a_guide_lands_on_whole_pixels_and_snaps_unless_ctrl_is_held() {
        let mut editor = editor();
        // Not near anything in the first scene: the position is rounded.
        assert!(pull_out(
            &mut editor,
            GuideAxis::Vertical,
            pos2(333.6, 800.0),
            Modifiers::NONE
        ));
        assert_eq!(guides(&editor, "ab"), [(GuideAxis::Vertical, 334.0)]);
        // Three short of the scene's centre at 500: it snaps there.
        assert!(pull_out(
            &mut editor,
            GuideAxis::Vertical,
            pos2(497.0, 800.0),
            Modifiers::NONE
        ));
        assert_eq!(guides(&editor, "ab")[1], (GuideAxis::Vertical, 500.0));
        // With Ctrl held it stays where it was let go.
        assert!(pull_out(
            &mut editor,
            GuideAxis::Vertical,
            pos2(497.0, 800.0),
            Modifiers::CTRL
        ));
        assert_eq!(guides(&editor, "ab")[2], (GuideAxis::Vertical, 497.0));
        // It snaps to the edge of a layer too: the card's left is at 100.
        assert!(pull_out(
            &mut editor,
            GuideAxis::Vertical,
            pos2(103.0, 800.0),
            Modifiers::NONE
        ));
        assert_eq!(guides(&editor, "ab")[3], (GuideAxis::Vertical, 100.0));
    }

    #[test]
    fn letting_go_on_a_ruler_makes_no_guide_and_leaves_no_step() {
        let mut editor = editor();
        let mut drag = editor.begin_guide(None, GuideAxis::Horizontal);
        editor
            .drag_guide(&mut drag, pos2(300.0, 300.0), Modifiers::CTRL, 1.0, false)
            .unwrap();
        assert_eq!(guides(&editor, "ab"), [(GuideAxis::Horizontal, 300.0)]);
        // Back onto the ruler: gone, until it comes out again.
        editor
            .drag_guide(&mut drag, pos2(300.0, -90.0), Modifiers::CTRL, 1.0, true)
            .unwrap();
        assert!(guides(&editor, "ab").is_empty());
        assert!(!editor.end_guide(drag));
        assert!(!editor.in_gesture());
        assert_eq!(editor.undo_label(), None);
    }

    #[test]
    fn moving_a_guide_is_one_step_and_dragging_it_off_removes_it() {
        let mut editor = editor();
        pull_out(
            &mut editor,
            GuideAxis::Vertical,
            pos2(200.0, 50.0),
            Modifiers::CTRL,
        );
        let guide = GuideRef {
            scene: id("ab"),
            index: 0,
        };
        let mut drag = editor.begin_guide(Some(guide.clone()), GuideAxis::Vertical);
        for x in [210.0, 260.0, 340.0] {
            editor
                .drag_guide(&mut drag, pos2(x, 50.0), Modifiers::CTRL, 1.0, false)
                .unwrap();
        }
        assert_eq!(guides(&editor, "ab"), [(GuideAxis::Vertical, 340.0)]);
        assert!(editor.end_guide(drag));
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Move guide"));
        editor.undo().unwrap();
        assert_eq!(guides(&editor, "ab"), [(GuideAxis::Vertical, 200.0)]);
        editor.redo().unwrap();

        // Grabbed and let go in the same place: nothing to undo.
        let mut drag = editor.begin_guide(Some(guide.clone()), GuideAxis::Vertical);
        editor
            .drag_guide(&mut drag, pos2(340.0, 50.0), Modifiers::CTRL, 1.0, false)
            .unwrap();
        assert!(!editor.end_guide(drag));
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Move guide"));

        // Dragged onto a ruler: removed, as a step of its own.
        let mut drag = editor.begin_guide(Some(guide), GuideAxis::Vertical);
        editor
            .drag_guide(&mut drag, pos2(340.0, 50.0), Modifiers::CTRL, 1.0, true)
            .unwrap();
        assert!(editor.end_guide(drag));
        assert!(guides(&editor, "ab").is_empty());
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Remove guide"));
        editor.undo().unwrap();
        assert_eq!(guides(&editor, "ab"), [(GuideAxis::Vertical, 340.0)]);
    }

    #[test]
    fn guides_are_removed_and_cleared_as_steps() {
        let mut editor = editor();
        for y in [100.0, 200.0, 300.0] {
            pull_out(
                &mut editor,
                GuideAxis::Horizontal,
                pos2(50.0, y),
                Modifiers::CTRL,
            );
        }
        let second = GuideRef {
            scene: id("ab"),
            index: 1,
        };
        assert!(editor.remove_guide(&second).unwrap());
        assert_eq!(
            guides(&editor, "ab"),
            [
                (GuideAxis::Horizontal, 100.0),
                (GuideAxis::Horizontal, 300.0)
            ]
        );
        // The place is gone now.
        assert!(
            !editor
                .remove_guide(&GuideRef {
                    scene: id("ab"),
                    index: 5
                })
                .unwrap()
        );
        assert!(editor.current_scene_has_guides());
        assert!(editor.clear_guides(&id("ab")).unwrap());
        assert!(guides(&editor, "ab").is_empty());
        assert!(!editor.current_scene_has_guides());
        assert!(!editor.clear_guides(&id("ab")).unwrap(), "nothing to clear");
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Clear guides"));
        // The whole list comes back with one undo, in its order.
        editor.undo().unwrap();
        assert_eq!(
            guides(&editor, "ab"),
            [
                (GuideAxis::Horizontal, 100.0),
                (GuideAxis::Horizontal, 300.0)
            ]
        );
    }

    #[test]
    fn guides_are_drawn_from_their_scene_and_move_with_it() {
        let mut editor = editor();
        pull_out(
            &mut editor,
            GuideAxis::Vertical,
            pos2(1200.0, 100.0),
            Modifiers::CTRL,
        );
        pull_out(
            &mut editor,
            GuideAxis::Horizontal,
            pos2(1200.0, 70.0),
            Modifiers::CTRL,
        );
        let lines = editor.guide_lines(None);
        assert_eq!(lines.len(), 2);
        let (reference, vertical) = &lines[0];
        assert_eq!(
            *reference,
            GuideRef {
                scene: id("ab2"),
                index: 0
            }
        );
        // 100 from the scene's left edge at 1100, across its height of 500.
        assert_eq!((vertical.at, vertical.span), (1200.0, [0.0, 500.0]));
        let horizontal = &lines[1].1;
        assert_eq!((horizontal.at, horizontal.span), (70.0, [1100.0, 1600.0]));
        assert!(lines.iter().all(|(_, line)| !line.selected));
        let selected = editor.guide_lines(Some(&lines[1].0));
        assert!(!selected[0].1.selected && selected[1].1.selected);
        // Moving the scene moves its guides and changes none of them.
        editor
            .apply(
                "Move scene",
                &[Edit::update(
                    "ab2",
                    [("x", Value::from(1500)), ("y", Value::from(40))],
                )],
            )
            .unwrap();
        assert_eq!(guides(&editor, "ab2").len(), 2);
        let moved = editor.guide_lines(None);
        assert_eq!(moved[0].1.at, 1600.0);
        assert_eq!(moved[1].1.at, 110.0);
        assert_eq!(editor.guide_world(&moved[0].0), Some(1600.0));
    }

    #[test]
    fn moving_a_guide_does_not_make_the_picture_of_its_scene_again() {
        let mut editor = editor();
        // The first change gives every scene a version of its own.
        pull_out(
            &mut editor,
            GuideAxis::Vertical,
            pos2(300.0, 100.0),
            Modifiers::CTRL,
        );
        let before = (
            editor.artboard_version(&id("ab")),
            editor.artboard_version(&id("ab2")),
        );
        let guide = GuideRef {
            scene: id("ab"),
            index: 0,
        };
        let mut drag = editor.begin_guide(Some(guide), GuideAxis::Vertical);
        editor
            .drag_guide(&mut drag, pos2(420.0, 100.0), Modifiers::CTRL, 1.0, false)
            .unwrap();
        editor.end_guide(drag);
        assert_eq!(
            (
                editor.artboard_version(&id("ab")),
                editor.artboard_version(&id("ab2"))
            ),
            before,
            "the pictures are still the ones made before"
        );
        // Moving the scene itself does.
        editor.apply("Move", &[Edit::set("ab", "x", 10)]).unwrap();
        assert_ne!(editor.artboard_version(&id("ab")), before.0);
    }

    #[test]
    fn the_distances_from_the_scene_edges_are_shown_while_dragging() {
        let mut editor = editor();
        let mut drag = editor.begin_guide(None, GuideAxis::Vertical);
        let shown = editor
            .drag_guide(&mut drag, pos2(250.0, 400.0), Modifiers::CTRL, 1.0, false)
            .unwrap();
        // The first scene is 1000 wide: 250 from the left, 750 to the right,
        // drawn across it where the pointer is.
        assert_eq!(
            shown.measurements,
            [
                Measurement {
                    from: pos2(0.0, 400.0),
                    to: pos2(250.0, 400.0),
                    label: "250".to_owned()
                },
                Measurement {
                    from: pos2(250.0, 400.0),
                    to: pos2(1000.0, 400.0),
                    label: "750".to_owned()
                }
            ]
        );
        // Horizontal ones count from the top, and stay inside the scene.
        editor.end_guide(drag);
        let mut drag = editor.begin_guide(None, GuideAxis::Horizontal);
        let shown = editor
            .drag_guide(&mut drag, pos2(5000.0, 120.0), Modifiers::CTRL, 1.0, false)
            .unwrap();
        assert_eq!(shown.measurements[0].label, "120");
        assert_eq!(shown.measurements[1].label, "880");
        assert_eq!(shown.measurements[0].from, pos2(1000.0, 0.0));
        // Taken off, nothing is shown.
        let shown = editor
            .drag_guide(&mut drag, pos2(5000.0, 120.0), Modifiers::CTRL, 1.0, true)
            .unwrap();
        assert!(shown.measurements.is_empty());
        editor.end_guide(drag);
    }

    #[test]
    fn a_scene_with_the_most_guides_takes_no_more() {
        let mut editor = editor();
        let full: Vec<Guide> = (0..MAX_GUIDES).map(|n| Guide::vertical(n as f64)).collect();
        editor
            .apply("Fill", &[set_guides(&id("ab"), &full)])
            .unwrap();
        let mut drag = editor.begin_guide(None, GuideAxis::Vertical);
        editor
            .drag_guide(&mut drag, pos2(600.5, 800.0), Modifiers::CTRL, 1.0, false)
            .unwrap();
        assert!(drag.found_full());
        assert_eq!(editor.guides_of(&id("ab")).len(), MAX_GUIDES);
        assert!(!editor.end_guide(drag));
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Fill"));
    }
}
