//! The canvas viewport: an infinite canvas with pan and zoom.
//!
//! The viewport draws what it is given and reports what the user did. It
//! shows each artboard from a texture handed to it and knows nothing about
//! documents or layers:
//!
//! - [`Camera`] holds the pan and zoom and converts between world and screen
//!   coordinates.
//! - [`Viewport`] is the widget. It handles pan and zoom itself and reports
//!   every other gesture as a [`ViewportEvent`] with positions in world
//!   coordinates.
//! - [`Overlays`] is what it draws over the artboards, from plain geometry:
//!   the selection box with its handles (or, for a straight line, its two
//!   ends), hover outlines, a marquee, snapping guides, measurements, a
//!   path being drawn with the pen and the points of a path being edited.
//! - [`hit_handle`] finds the [`Handle`] of a selection box under the
//!   pointer, for rotated boxes too, and [`hit_gradient`] the same while a
//!   gradient is being edited: a point of the gradient, or the box's handle
//!   where that is nearer.
//! - [`Rulers`] are the numbered strips along the top and left edges, and
//!   the [`GuideLine`]s pulled out of them; the viewport reports pulling
//!   one out, moving it and clicking it as events.
//!
//! Hit testing of handles lives here. Hit testing of layers belongs to the
//! engine, which knows their shapes.

mod camera;
mod handles;
mod overlay;
mod rulers;
mod widget;

pub use camera::{Camera, MAX_ZOOM, MIN_ZOOM, ZOOM_STOPS, next_zoom_stop, previous_zoom_stop};
pub use handles::{
    Anchor, GradientHandle, Handle, HandleMetrics, LineEnd, OrientedBox, handle_cursor,
    hit_gradient, hit_handle, hit_line_end,
};
pub use overlay::{GradientHandles, Measurement, Overlays, PenOverlay, PointState, PointsOverlay};
pub use rulers::{GUIDE_OVERHANG, GUIDE_REACH, GuideAxis, GuideLine, Rulers, Ticks, ticks};
pub use widget::{Artboard, Viewport, ViewportEvent, ViewportOutput};
