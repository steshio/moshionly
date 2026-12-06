//! The viewport widget: draws the canvas and turns gestures into events.

use egui::{
    Align2, Color32, CursorIcon, Key as KeyboardKey, LayerId, Modifiers, Order, PointerButton,
    Pos2, Rect, Response, Sense, Stroke, TextureId, Ui, Vec2, pos2,
};

use super::{
    camera::Camera,
    handles::{Handle, HandleMetrics, handle_cursor, hit_gradient, hit_line_end},
    overlay::{self, Overlays},
    rulers::{self, GuideAxis, Rulers},
};
use crate::{
    key::Key,
    theme::{Theme, icons},
    widgets::{NameEdit, name_field, paint},
};

/// One artboard to show on the canvas.
#[derive(Clone, Debug)]
pub struct Artboard<'a> {
    /// The artboard's key, handed back in events.
    pub key: Key,
    /// The name shown above the artboard.
    pub name: &'a str,
    /// Position and size in world coordinates.
    pub rect: Rect,
    /// The rendered artboard. Until it arrives, `fill` is shown.
    pub texture: Option<TextureId>,
    /// The part of the artboard the texture covers, in world coordinates.
    /// `None` when it covers the whole artboard. Close up, only the part on
    /// screen is rendered; the rest shows `fill`.
    pub texture_rect: Option<Rect>,
    /// The artboard's background colour.
    pub fill: Color32,
    /// Whether the artboard is selected; its name is then accent-coloured.
    pub selected: bool,
}

/// Something the user did on the canvas.
///
/// Positions are in world coordinates unless named otherwise. The viewport
/// reports gestures; deciding what they hit and what they mean (select, draw
/// a shape, move a layer) is up to the caller.
#[derive(Clone, Debug, PartialEq)]
pub enum ViewportEvent {
    /// A click with the primary button. A double click sends this for both
    /// clicks and then [`DoubleClicked`](Self::DoubleClicked).
    Clicked {
        /// Where.
        world: Pos2,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// The second click of a double click.
    DoubleClicked {
        /// Where.
        world: Pos2,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// A click with the secondary button: time for a context menu.
    SecondaryClicked {
        /// Where, in world coordinates.
        world: Pos2,
        /// Where, on screen.
        screen: Pos2,
    },
    /// The name above an artboard was clicked.
    ArtboardNameClicked {
        /// The artboard.
        key: Key,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// The name above an artboard was clicked with the secondary button:
    /// time for the scene's context menu.
    ArtboardNameSecondaryClicked {
        /// The artboard.
        key: Key,
        /// Where, on screen.
        screen: Pos2,
    },
    /// The name above an artboard was double-clicked: time to rename it.
    /// Its first click was reported as
    /// [`ArtboardNameClicked`](Self::ArtboardNameClicked).
    ArtboardNameDoubleClicked {
        /// The artboard.
        key: Key,
    },
    /// The field in place of an artboard's name (see
    /// [`Viewport::rename`]) was left: with the name typed, by Enter or a
    /// click elsewhere, or `None` when Escape cancelled it.
    ArtboardNameEdited {
        /// The artboard.
        key: Key,
        /// The name typed, untrimmed.
        name: Option<String>,
    },
    /// A drag began on the name above an artboard. `world` is where the
    /// button went down. Later movement of the same drag is reported as
    /// [`Dragged`](Self::Dragged) and [`DragStopped`](Self::DragStopped).
    ArtboardNameDragStarted {
        /// The artboard.
        key: Key,
        /// Where the button went down.
        world: Pos2,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// A drag with the primary button began. `world` is where the button
    /// went down, not where the pointer is by now.
    DragStarted {
        /// Where the button went down.
        world: Pos2,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// The pointer moved during a drag. Sent every frame of the drag.
    Dragged {
        /// Where the pointer is.
        world: Pos2,
        /// The modifier keys held now.
        modifiers: Modifiers,
    },
    /// The drag ended.
    DragStopped {
        /// Where the button was released.
        world: Pos2,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// A drag began on a handle of the selection box. `world` is where the
    /// button went down.
    HandleDragStarted {
        /// Which handle.
        handle: Handle,
        /// Where the button went down.
        world: Pos2,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// The pointer moved while dragging a handle. Sent every frame of the
    /// drag.
    HandleDragged {
        /// Which handle.
        handle: Handle,
        /// Where the pointer is.
        world: Pos2,
        /// The modifier keys held now: Shift usually keeps proportions or
        /// snaps the angle, Alt resizes about the centre.
        modifiers: Modifiers,
    },
    /// The handle was let go.
    HandleDragStopped {
        /// Which handle.
        handle: Handle,
        /// Where the button was released.
        world: Pos2,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// A drag began on a guide, or on a ruler to pull a new guide out of it.
    /// Later movement of the same drag is reported as
    /// [`GuideDragged`](Self::GuideDragged) and
    /// [`GuideDragStopped`](Self::GuideDragStopped).
    GuideDragStarted {
        /// The index of the guide in [`Rulers::guides`], or `None` for a
        /// new one pulled out of a ruler.
        guide: Option<usize>,
        /// Which way the guide runs.
        axis: GuideAxis,
        /// Where the button went down.
        world: Pos2,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// The pointer moved while dragging a guide. Sent every frame of the
    /// drag.
    GuideDragged {
        /// Where the pointer is.
        world: Pos2,
        /// The modifier keys held now.
        modifiers: Modifiers,
        /// The pointer is on a ruler or off the canvas: letting go there
        /// takes the guide off.
        off: bool,
    },
    /// The guide was let go.
    GuideDragStopped {
        /// Where the button was released.
        world: Pos2,
        /// The modifier keys held.
        modifiers: Modifiers,
        /// The pointer is on a ruler or off the canvas: the guide is taken
        /// off.
        off: bool,
    },
    /// A click on a guide. It is not reported as a click on the canvas.
    GuideClicked {
        /// The index of the guide in [`Rulers::guides`].
        guide: usize,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
}

/// What [`Viewport::show`] reports back.
pub struct ViewportOutput {
    /// The response of the canvas area.
    pub response: Response,
    /// What the user did this frame, in order.
    pub events: Vec<ViewportEvent>,
    /// The world position under the pointer while it hovers the canvas.
    pub pointer: Option<Pos2>,
    /// The handle of the selection box under the pointer, or being dragged.
    pub handle: Option<Handle>,
}

/// An infinite canvas.
///
/// - **Pan**: drag with the middle button, drag while holding Space, or
///   scroll (two fingers on a trackpad).
/// - **Zoom**: pinch, or scroll while holding ⌘ (Ctrl elsewhere); the point
///   under the pointer stays put.
/// - **Handles**: the selection box in the [`Overlays`] can be grabbed by
///   its corners and edges to resize and just outside its corners to rotate.
///   The viewport finds the handle; what dragging it does is up to the
///   caller.
///
/// The viewport owns no state except the gesture in progress: the camera is
/// the caller's, and everything it draws is handed to it each frame.
#[must_use = "call show()"]
pub struct Viewport<'a> {
    camera: &'a mut Camera,
    artboards: &'a [Artboard<'a>],
    overlays: Option<&'a Overlays>,
    rulers: Option<&'a Rulers<'a>>,
    cursor: Option<CursorIcon>,
    keys: bool,
    rename: Option<(Key, &'a mut NameEdit)>,
}

/// The gesture a drag on the canvas belongs to, remembered while it lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gesture {
    /// Moving the camera.
    Pan,
    /// A drag on a handle of the selection box.
    Handle(Handle),
    /// A drag on a guide, reported as events.
    Guide(GuideAxis),
    /// A drag on the content, reported as events.
    Content,
    /// A drag that means nothing (the secondary button).
    Ignored,
}

impl<'a> Viewport<'a> {
    /// A viewport looking through `camera`.
    pub fn new(camera: &'a mut Camera) -> Self {
        Self {
            camera,
            artboards: &[],
            overlays: None,
            rulers: None,
            cursor: None,
            keys: true,
            rename: None,
        }
    }

    /// The rulers along the edges and the guide lines over the artboards.
    /// Pulling a guide out of a ruler, grabbing one and clicking one are
    /// reported as events.
    pub fn rulers(mut self, rulers: &'a Rulers<'a>) -> Self {
        self.rulers = Some(rulers);
        self
    }

    /// Shows a field in place of the name of the artboard `key`, editing
    /// `name`, at any zoom. How it ends is reported as
    /// [`ViewportEvent::ArtboardNameEdited`].
    pub fn rename(mut self, key: Key, name: &'a mut NameEdit) -> Self {
        self.rename = Some((key, name));
        self
    }

    /// What to draw over the artboards: selection, hover, marquee, guides.
    pub fn overlays(mut self, overlays: &'a Overlays) -> Self {
        self.overlays = Some(overlays);
        self
    }

    /// The artboards to draw, back to front.
    pub fn artboards(mut self, artboards: &'a [Artboard<'a>]) -> Self {
        self.artboards = artboards;
        self
    }

    /// The pointer shape over the canvas, for the active tool.
    pub fn cursor(mut self, cursor: CursorIcon) -> Self {
        self.cursor = Some(cursor);
        self
    }

    /// Whether the canvas may use the keyboard: holding Space to pan. Not
    /// while a field or the command palette has it, where Space types.
    /// On unless said otherwise.
    pub fn keys(mut self, keys: bool) -> Self {
        self.keys = keys;
        self
    }

    /// Draws the canvas in `rect` and handles its gestures.
    pub fn show(self, ui: &mut Ui, rect: Rect) -> ViewportOutput {
        let theme = Theme::of(ui);
        let id = ui.make_persistent_id("viewport");
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let camera = self.camera;
        let mut rename = self.rename;
        let mut events = Vec::new();

        let (space_down, modifiers) = ui.input(|i| (i.key_down(KeyboardKey::Space), i.modifiers));
        // Space types a space while a field has the keyboard.
        let space_down = space_down && self.keys;

        let rulers = self.rulers;
        let inside_strips = |pointer: Option<Pos2>| {
            rulers.zip(pointer).is_some_and(|(rulers, at)| {
                rulers.visible
                    && (rulers.top_strip(theme).contains(at)
                        || rulers.left_strip(theme).contains(at))
            })
        };

        // Scrolling pans, pinching and ⌘-scrolling zoom.
        if response.hovered() || inside_strips(ui.input(|i| i.pointer.hover_pos())) {
            let (zoom, scroll, pointer) = ui.input(|i| {
                (
                    i.zoom_delta(),
                    i.smooth_scroll_delta(),
                    i.pointer.hover_pos(),
                )
            });
            if zoom != 1.0 {
                camera.zoom_about(rect, pointer.unwrap_or(rect.center()), zoom);
            } else if scroll != Vec2::ZERO {
                camera.pan(scroll);
            }
        }

        // The handle of the selection box under a screen position.
        let metrics = HandleMetrics {
            size: theme.size.handle,
            rotate_zone: theme.size.rotate_zone,
        };
        let selection = self.overlays.and_then(|overlays| overlays.selection);
        let line = self.overlays.and_then(|overlays| overlays.line);
        let gradient = self
            .overlays
            .and_then(|overlays| overlays.gradient.as_ref());
        let handle_at = |camera: &Camera, screen: Pos2| {
            // A selected line is held by its two ends, not by a box.
            if let Some(ends) = line {
                let on_screen = ends.map(|end| camera.world_to_screen(rect, end));
                return hit_line_end(on_screen, screen, metrics);
            }
            // The points of a gradient being edited sit on the box, often on
            // its handles, and win them there.
            let points: Vec<_> = gradient
                .iter()
                .flat_map(|gradient| &gradient.points)
                .map(|(handle, at, _)| (*handle, camera.world_to_screen(rect, *at)))
                .collect();
            let on_screen = selection.map(|selection| selection.to_screen(camera, rect));
            hit_gradient(&points, on_screen.as_ref(), screen, metrics)
        };

        // The guide line under a screen position, by its index.
        let guides = rulers.map_or(&[][..], |rulers| rulers.guides);
        let guide_at = |camera: &Camera, screen: Pos2| {
            rulers.and_then(|rulers| rulers.guide_at(theme, camera, rect, screen))
        };
        // Whether letting a guide go with the pointer here takes it off.
        let takes_off = |screen: Option<Pos2>| {
            rulers
                .zip(screen)
                .is_some_and(|(rulers, at)| rulers.takes_off(theme, at))
        };

        // Drags: decide once, at the start, what the drag is.
        let gesture_id = id.with("gesture");
        if response.drag_started() {
            let origin = ui
                .input(|i| i.pointer.press_origin())
                .or(response.interact_pointer_pos())
                .unwrap_or(rect.center());
            let primary = response.dragged_by(PointerButton::Primary);
            let gesture = if response.dragged_by(PointerButton::Middle) || (space_down && primary) {
                Gesture::Pan
            } else if !primary {
                Gesture::Ignored
            } else if let Some(handle) = handle_at(camera, origin) {
                Gesture::Handle(handle)
            } else if let Some(guide) = guide_at(camera, origin) {
                Gesture::Guide(guides[guide].axis)
            } else {
                Gesture::Content
            };
            ui.data_mut(|d| d.insert_temp(gesture_id, gesture));
            let world = camera.screen_to_world(rect, origin);
            match gesture {
                // A drag is only recognised after the pointer has moved a
                // little; make up for that first stretch.
                Gesture::Pan => camera
                    .pan(response.total_drag_delta().unwrap_or_default() - response.drag_delta()),
                Gesture::Handle(handle) => events.push(ViewportEvent::HandleDragStarted {
                    handle,
                    world,
                    modifiers,
                }),
                Gesture::Guide(axis) => events.push(ViewportEvent::GuideDragStarted {
                    guide: guide_at(camera, origin),
                    axis,
                    world,
                    modifiers,
                }),
                Gesture::Content => events.push(ViewportEvent::DragStarted { world, modifiers }),
                Gesture::Ignored => {}
            }
        }
        let gesture: Option<Gesture> = ui.data(|d| d.get_temp(gesture_id));
        let pointer_screen = response
            .interact_pointer_pos()
            .or(ui.input(|i| i.pointer.latest_pos()));
        let pointer_world =
            |camera: &Camera| camera.screen_to_world(rect, pointer_screen.unwrap_or(rect.center()));
        if response.dragged() {
            let travelled = has_travelled(ui, id);
            match gesture {
                Some(Gesture::Pan) => camera.pan(response.drag_delta()),
                Some(Gesture::Handle(handle)) if travelled => {
                    events.push(ViewportEvent::HandleDragged {
                        handle,
                        world: pointer_world(camera),
                        modifiers,
                    });
                }
                Some(Gesture::Guide(_)) if travelled => {
                    events.push(ViewportEvent::GuideDragged {
                        world: pointer_world(camera),
                        modifiers,
                        off: takes_off(pointer_screen),
                    });
                }
                Some(Gesture::Content) if travelled => events.push(ViewportEvent::Dragged {
                    world: pointer_world(camera),
                    modifiers,
                }),
                Some(_) | None => {}
            }
        }
        if response.drag_stopped() {
            match gesture {
                Some(Gesture::Handle(handle)) => events.push(ViewportEvent::HandleDragStopped {
                    handle,
                    world: pointer_world(camera),
                    modifiers,
                }),
                Some(Gesture::Guide(_)) => events.push(ViewportEvent::GuideDragStopped {
                    world: pointer_world(camera),
                    modifiers,
                    off: takes_off(pointer_screen),
                }),
                Some(Gesture::Content) => events.push(ViewportEvent::DragStopped {
                    world: pointer_world(camera),
                    modifiers,
                }),
                _ => {}
            }
            ui.data_mut(|d| d.remove::<Gesture>(gesture_id));
            forget_travel(ui, id);
        }

        // Clicks. Holding Space means "about to pan", not "click".
        if let Some(screen) = response.interact_pointer_pos() {
            let world = camera.screen_to_world(rect, screen);
            // A click on a guide is about the guide, not what is under it.
            let on_guide = guide_at(camera, screen);
            if response.clicked() && !space_down {
                match on_guide {
                    Some(guide) => events.push(ViewportEvent::GuideClicked { guide, modifiers }),
                    None => events.push(ViewportEvent::Clicked { world, modifiers }),
                }
            }
            if response.double_clicked() && !space_down && on_guide.is_none() {
                events.push(ViewportEvent::DoubleClicked { world, modifiers });
            }
            if response.secondary_clicked() {
                events.push(ViewportEvent::SecondaryClicked { world, screen });
            }
        }

        // The handle in play: the one being dragged, or the one under the
        // pointer.
        let panning = response.dragged() && gesture == Some(Gesture::Pan);
        let handle = match gesture {
            Some(Gesture::Handle(handle)) if response.dragged() => Some(handle),
            Some(_) if response.dragged() => None,
            _ if space_down => None,
            _ => response
                .hover_pos()
                .and_then(|screen| handle_at(camera, screen)),
        };

        // Painting.
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, theme.color.canvas);
        for artboard in self.artboards {
            let screen = snap_rect(camera.rect_to_screen(rect, artboard.rect));
            if !screen.intersects(rect.expand(32.0)) {
                continue;
            }
            painter.add(theme.shadow.artboard.as_shape(screen, 0.0));
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            match (artboard.texture, artboard.texture_rect) {
                (Some(texture), None) => {
                    painter.image(texture, screen, uv, Color32::WHITE);
                }
                (Some(texture), Some(part)) => {
                    painter.rect_filled(screen, 0.0, artboard.fill);
                    let part = camera.rect_to_screen(rect, part);
                    painter.with_clip_rect(screen.intersect(rect)).image(
                        texture,
                        part,
                        uv,
                        Color32::WHITE,
                    );
                }
                (None, _) => {
                    painter.rect_filled(screen, 0.0, artboard.fill);
                }
            }
            let editing = rename
                .as_mut()
                .filter(|(key, _)| *key == artboard.key)
                .map(|(_, name)| &mut **name);
            events.extend(artboard_name(
                ui, rect, screen, artboard, camera, modifiers, editing,
            ));
        }
        if let Some(rulers) = rulers {
            rulers::paint_guides(ui, rect, camera, rulers);
        }
        if let Some(overlays) = self.overlays {
            overlay::paint(ui, rect, camera, overlays);
        }
        if let Some(rulers) = rulers {
            rulers::paint_strips(ui, rect, camera, rulers);
            events.extend(ruler_events(ui, rect, camera, rulers, modifiers));
        }

        // Pointer shape.
        let hovered_guide = response
            .hover_pos()
            .filter(|_| response.hovered() && !space_down && gesture.is_none())
            .and_then(|screen| guide_at(camera, screen))
            .map(|guide| guides[guide].axis);
        if panning {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if let Some(Gesture::Guide(axis)) = gesture.filter(|_| response.dragged()) {
            ui.ctx().set_cursor_icon(guide_cursor(axis));
        } else if let Some(axis) = hovered_guide.filter(|_| handle.is_none()) {
            ui.ctx().set_cursor_icon(guide_cursor(axis));
        } else if let Some(handle) = handle {
            let rotation = selection.map_or(0.0, |s| s.rotation);
            match handle_cursor(handle, rotation) {
                Some(cursor) => ui.ctx().set_cursor_icon(cursor),
                None => {
                    if let Some(screen) = pointer_screen {
                        rotate_badge(ui, id, screen);
                    }
                }
            }
        } else if response.hovered() {
            if space_down {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            } else if let Some(cursor) = self.cursor {
                ui.ctx().set_cursor_icon(cursor);
            }
        }

        let pointer = response
            .hover_pos()
            .map(|screen| camera.screen_to_world(rect, screen));
        ViewportOutput {
            response,
            events,
            pointer,
            handle,
        }
    }
}

/// The pointer shape over a guide: it moves across its own direction.
fn guide_cursor(axis: GuideAxis) -> CursorIcon {
    match axis {
        GuideAxis::Vertical => CursorIcon::ResizeHorizontal,
        GuideAxis::Horizontal => CursorIcon::ResizeVertical,
    }
}

/// The two rulers as widgets: a drag that starts on one pulls a new guide
/// out of it, a horizontal one from the ruler along the top and a vertical
/// one from the ruler down the side. Reports it as events, and does the same
/// for nothing else. The rulers take every press on them, so a click on a
/// ruler does not reach the canvas under it.
fn ruler_events(
    ui: &mut Ui,
    viewport: Rect,
    camera: &Camera,
    rulers: &Rulers<'_>,
    modifiers: Modifiers,
) -> Vec<ViewportEvent> {
    let theme = Theme::of(ui);
    let mut events = Vec::new();
    if !rulers.visible {
        return events;
    }
    for (name, label, strip, axis) in [
        (
            "top",
            "Ruler along the top",
            rulers.top_strip(theme),
            GuideAxis::Horizontal,
        ),
        (
            "left",
            "Ruler down the left side",
            rulers.left_strip(theme),
            GuideAxis::Vertical,
        ),
    ] {
        let strip = strip.intersect(viewport);
        if !strip.is_positive() {
            continue;
        }
        let id = ui.make_persistent_id(("canvas-ruler", name));
        let response = ui.interact(strip, id, Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        if !rulers.editable {
            continue;
        }
        let world_at = |screen: Pos2| camera.screen_to_world(viewport, screen);
        let off = |screen: Pos2| rulers.takes_off(theme, screen);
        if response.drag_started() {
            let origin = ui
                .input(|i| i.pointer.press_origin())
                .or(response.interact_pointer_pos())
                .unwrap_or(strip.center());
            events.push(ViewportEvent::GuideDragStarted {
                guide: None,
                axis,
                world: world_at(origin),
                modifiers,
            });
        }
        if response.dragged() {
            ui.ctx().set_cursor_icon(guide_cursor(axis));
            if let Some(screen) = response.interact_pointer_pos()
                && has_travelled(ui, id)
            {
                events.push(ViewportEvent::GuideDragged {
                    world: world_at(screen),
                    modifiers,
                    off: off(screen),
                });
            }
        }
        if response.drag_stopped() {
            forget_travel(ui, id);
            let screen = response
                .interact_pointer_pos()
                .or(ui.input(|i| i.pointer.latest_pos()))
                .unwrap_or(strip.center());
            events.push(ViewportEvent::GuideDragStopped {
                world: world_at(screen),
                modifiers,
                off: off(screen),
            });
        }
    }
    events
}

/// There is no system pointer for "rotate", so a small badge beside the
/// pointer says it instead.
fn rotate_badge(ui: &Ui, id: egui::Id, pointer: Pos2) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let painter = ui
        .ctx()
        .layer_painter(LayerId::new(Order::Tooltip, id.with("rotate-badge")));
    let center = pointer + Vec2::new(14.0, 16.0);
    painter.circle(center, 9.0, c.raised, Stroke::new(1.0, c.border_strong));
    icons::paint(&painter, center, icons::ARROW_CLOCKWISE, 12.0, c.text);
}

/// Draws the name above an artboard and reports a click, a double-click or
/// a drag on it. While `editing` holds a name, a field to change it takes
/// its place.
fn artboard_name(
    ui: &mut Ui,
    viewport: Rect,
    screen: Rect,
    artboard: &Artboard<'_>,
    camera: &Camera,
    modifiers: Modifiers,
    editing: Option<&mut NameEdit>,
) -> Vec<ViewportEvent> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let line = Rect::from_min_max(
        pos2(screen.left(), screen.top() - 20.0),
        pos2(screen.right(), screen.top() - 5.0),
    );
    if let Some(edit) = editing {
        // As wide as the name needs, however small the artboard is drawn.
        let typed = paint::line(ui, &edit.text, theme.small(), c.text);
        let width = (typed.size().x + theme.space.xxl).max(120.0);
        let field = Rect::from_min_size(
            pos2(line.left() - theme.space.sm, line.top() - 2.0),
            egui::vec2(width, 20.0),
        );
        // Kept inside the canvas, focus ring and all, when the scene's top
        // is at its edge.
        let room = theme.space.xs;
        let field = field.translate(egui::vec2(
            (viewport.left() + room - field.left()).max(0.0),
            (viewport.top() + room - field.top()).max(0.0),
        ));
        let id = ui.make_persistent_id(("artboard-name-field", artboard.key.as_str()));
        return match name_field(ui, field, edit, id, "Scene name", theme.small()) {
            Some(keep) => vec![ViewportEvent::ArtboardNameEdited {
                key: artboard.key.clone(),
                name: keep.then(|| edit.text.clone()),
            }],
            None => Vec::new(),
        };
    }
    // No room for a name above a tiny artboard.
    if screen.width() < 32.0 {
        return Vec::new();
    }
    // Laid out without a colour, so the ink chosen below applies.
    let galley = paint::elided(
        ui,
        artboard.name,
        theme.small(),
        Color32::PLACEHOLDER,
        line.width(),
    );
    let text_rect = Align2::LEFT_BOTTOM.align_size_within_rect(galley.size(), line);
    let hit = text_rect.expand(2.0).intersect(viewport);
    let response = if hit.is_positive() {
        Some(ui.interact(
            hit,
            ui.make_persistent_id(("artboard-name", artboard.key.as_str())),
            Sense::click_and_drag(),
        ))
    } else {
        None
    };
    let hovered = response.as_ref().is_some_and(Response::hovered);
    let ink = if artboard.selected {
        c.accent_text
    } else if hovered {
        c.text
    } else {
        c.text_secondary
    };
    ui.painter_at(viewport)
        .galley(paint::snap(text_rect.min), galley, ink);
    let Some(response) = response else {
        return Vec::new();
    };
    let world_at = |screen: Pos2| camera.screen_to_world(viewport, screen);
    let mut events = Vec::new();
    if response.drag_started() {
        let origin = ui
            .input(|i| i.pointer.press_origin())
            .unwrap_or_else(|| response.interact_pointer_pos().unwrap_or(hit.center()));
        events.push(ViewportEvent::ArtboardNameDragStarted {
            key: artboard.key.clone(),
            world: world_at(origin),
            modifiers,
        });
    }
    if response.dragged()
        && let Some(screen) = response.interact_pointer_pos()
        && has_travelled(ui, response.id)
    {
        events.push(ViewportEvent::Dragged {
            world: world_at(screen),
            modifiers,
        });
    }
    if response.drag_stopped() {
        forget_travel(ui, response.id);
        let screen = response.interact_pointer_pos().unwrap_or_else(|| {
            ui.input(|i| i.pointer.press_origin())
                .unwrap_or(hit.center())
        });
        events.push(ViewportEvent::DragStopped {
            world: world_at(screen),
            modifiers,
        });
    }
    if response.clicked() {
        events.push(ViewportEvent::ArtboardNameClicked {
            key: artboard.key.clone(),
            modifiers,
        });
    }
    if response.double_clicked() {
        events.push(ViewportEvent::ArtboardNameDoubleClicked {
            key: artboard.key.clone(),
        });
    }
    if response.secondary_clicked() {
        events.push(ViewportEvent::ArtboardNameSecondaryClicked {
            key: artboard.key.clone(),
            screen: response.interact_pointer_pos().unwrap_or(hit.center()),
        });
    }
    events
}

/// Whether the pointer of the drag on the widget `id` has gone further from
/// where the button went down than a click may wander, at any moment of
/// this press.
///
/// A press held still for a moment becomes a drag without the pointer
/// moving. Until it really moves, such a drag reports no movement, so that
/// a hand's tremor does not nudge what is under it.
fn has_travelled(ui: &Ui, id: egui::Id) -> bool {
    let key = id.with("travelled");
    if ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
        return true;
    }
    let reach = ui.ctx().options(|o| o.input_options.max_click_dist);
    let travelled = ui.input(|i| {
        let pointer = &i.pointer;
        pointer
            .press_origin()
            .zip(pointer.latest_pos())
            .is_some_and(|(origin, now)| origin.distance(now) > reach)
    });
    if travelled {
        ui.data_mut(|d| d.insert_temp(key, true));
    }
    travelled
}

/// Forgets how far the drag on the widget `id` went, once it ends.
fn forget_travel(ui: &Ui, id: egui::Id) {
    ui.data_mut(|d| d.remove::<bool>(id.with("travelled")));
}

/// Moves a rectangle so its top-left corner is on a whole point, which keeps
/// artboard edges crisp without changing their size.
fn snap_rect(rect: Rect) -> Rect {
    Rect::from_min_size(paint::snap(rect.min), rect.size())
}
