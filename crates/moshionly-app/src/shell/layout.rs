//! Where the parts of the window go.
//!
//! Docked is the default: the panels tile the window edge to edge, the
//! layers panel on the left and the right panel on the right, and the
//! timeline runs under both. Floating is the other choice: panels sit over a
//! full-bleed canvas with a 12px gap from the window edges and from each
//! other, the timeline spans the whole width at the bottom, and the layers
//! panel and the right panel stop above it.
//!
//! ```text
//! docked                            floating
//! +------------------------------+  +--------------------------------+
//! | top bar                      |  | top bar                        |
//! +------+---------------+-------+  |  +------+            +------+  |
//! |layers|    canvas     | right |  |  |layers|   canvas   |right |  |
//! |      |               | panel |  |  |      |            |panel |  |
//! +------+---------------+-------+  |  +------+------------+------+  |
//! | timeline                     |  |  +--------------------------+  |
//! +------------------------------+  |  | timeline                 |  |
//!                                   |  +--------------------------+  |
//!                                   +--------------------------------+
//! ```
//!
//! The right panel holds the Design, Animate and Vibe tabs. It has one
//! width, whichever tab shows, so that switching tabs never moves its edge.
//!
//! [`PanelSizes`] is what the user chose by dragging the splitters; it is
//! saved with the settings. [`ShellLayout::arrange`] turns it into rectangles
//! for a window of any size, giving way gracefully when the window is too
//! small for everything.

use std::ops::RangeInclusive;

use egui::{Rect, Vec2, pos2};
use serde::{Deserialize, Serialize};

use crate::theme::{Size, Theme};

/// The least room the canvas keeps when panels are dragged wider or the
/// window gets small. It is wide enough for the tool bar with a little air on
/// each side (a test in `tool_bar.rs` keeps the two in step).
pub const CANVAS_MIN: Vec2 = Vec2::new(320.0, 160.0);

/// The gap around floating panels, the same 12px as the spacing scale's
/// panel padding.
pub const PANEL_GAP: f32 = 12.0;

/// The least width the floating layout leaves clear between the side
/// panels. The tool bar sits in that part of the canvas, so it is at least
/// the tool bar's width (a test in `tool_bar.rs` keeps the two in step) and
/// more than [`CANVAS_MIN`]'s width.
pub const FLOATING_CLEAR_MIN_WIDTH: f32 = 336.0;

/// The least height the floating layers panel and right panel keep when
/// the timeline is dragged taller or the window gets short.
///
/// 240 is enough for the layers panel to show its tabs, the search box and
/// a handful of rows, and for the right panel to show its tab strip and the
/// first section of the inspector or the chat's composer with a few lines
/// above it. It is also more than [`CANVAS_MIN`]'s height, so the gap in
/// the middle of the window stays usable too.
pub const SIDE_PANEL_MIN_HEIGHT: f32 = 240.0;

/// Whether panels tile the window or float over the canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutStyle {
    /// Panels tile the window, edge to edge.
    #[default]
    Docked,
    /// Panels float over a full-bleed canvas, 12px from the edges.
    Floating,
}

impl LayoutStyle {
    /// Every style, in menu order.
    pub const ALL: [Self; 2] = [Self::Docked, Self::Floating];

    /// The name shown in menus.
    pub fn label(self) -> &'static str {
        match self {
            Self::Floating => "Floating",
            Self::Docked => "Docked",
        }
    }
}

/// The sizes of the resizable panels, as the user left them.
///
/// Settings saved before the right panel had one width for all its tabs
/// also hold a width for Vibe (`chat`). It is still read, once, and folded
/// into [`right`](Self::right) (see [`SavedPanelSizes`]); it is never
/// written again.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedPanelSizes")]
pub struct PanelSizes {
    /// Width of the layers panel.
    pub left: f32,
    /// Width of the right panel, whichever of its tabs shows.
    pub right: f32,
    /// Height of the timeline.
    pub timeline: f32,
    /// Whether the right panel was showing its Vibe tab. The name is the
    /// one from when the chat had a panel of its own, so that settings
    /// saved then still load.
    pub chat_open: bool,
}

impl Default for PanelSizes {
    fn default() -> Self {
        let size = &Theme::light().size;
        Self {
            left: size.left_panel,
            right: size.right_panel,
            timeline: size.timeline,
            chat_open: false,
        }
    }
}

/// What a settings file holds for the panel sizes: [`PanelSizes`] as it is
/// read, plus the width the chat had of its own in older files.
///
/// The old width is a plain number when it is there (`chat: 340.0`) and
/// missing when it is not, so a file saved by this version, which never
/// writes it, is not changed by being read.
#[derive(Deserialize)]
#[serde(default)]
struct SavedPanelSizes {
    left: f32,
    right: f32,
    #[serde(deserialize_with = "some_width")]
    chat: Option<f32>,
    timeline: f32,
    chat_open: bool,
}

impl Default for SavedPanelSizes {
    fn default() -> Self {
        let sizes = PanelSizes::default();
        Self {
            left: sizes.left,
            right: sizes.right,
            chat: None,
            timeline: sizes.timeline,
            chat_open: sizes.chat_open,
        }
    }
}

/// Reads a width that is there as `Some` of it.
fn some_width<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<f32>, D::Error> {
    f32::deserialize(deserializer).map(Some)
}

impl From<SavedPanelSizes> for PanelSizes {
    /// The right panel keeps the larger of its own width and the one the
    /// chat had. The chat was wider by default, so this keeps it as roomy as
    /// it was left, and gives the tab names room on the first run.
    fn from(saved: SavedPanelSizes) -> Self {
        let right = match saved.chat.filter(|chat| chat.is_finite()) {
            Some(chat) if saved.right.is_finite() => saved.right.max(chat),
            // The panel's own width is unusable: the old one is better.
            Some(chat) => chat,
            None => saved.right,
        };
        Self {
            left: saved.left,
            right,
            timeline: saved.timeline,
            chat_open: saved.chat_open,
        }
    }
}

impl PanelSizes {
    /// The sizes with anything unusable replaced: a settings file can hold
    /// any number, including ones that are not numbers.
    pub fn sanitized(self, size: &Size) -> Self {
        let defaults = Self::default();
        let width = |value: f32, default: f32| {
            if value.is_finite() {
                value.clamp(size.panel_min, size.panel_max)
            } else {
                default
            }
        };
        Self {
            left: width(self.left, defaults.left),
            right: width(self.right, defaults.right),
            timeline: if self.timeline.is_finite() {
                self.timeline.max(size.timeline_min)
            } else {
                defaults.timeline
            },
            chat_open: self.chat_open,
        }
    }
}

/// The rectangle of every part of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellLayout {
    /// The bar across the top.
    pub top_bar: Rect,
    /// The layers panel.
    pub left: Rect,
    /// The canvas.
    pub canvas: Rect,
    /// The right panel: Design, Animate or Vibe.
    pub right: Rect,
    /// The timeline.
    pub timeline: Rect,
    /// The part of the canvas that is not covered by panels. Zoom-to-fit
    /// uses this so a scene opens in the gap, not under a panel.
    pub clear: Rect,
}

/// How far each splitter may be dragged in the current window.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelLimits {
    /// Allowed widths of the layers panel.
    pub left: RangeInclusive<f32>,
    /// Allowed widths of the right panel.
    pub right: RangeInclusive<f32>,
    /// Allowed heights of the timeline.
    pub timeline: RangeInclusive<f32>,
}

impl ShellLayout {
    /// Lays out `window` in `style`.
    pub fn arrange(window: Rect, sizes: &PanelSizes, size: &Size, style: LayoutStyle) -> Self {
        match style {
            LayoutStyle::Docked => Self::docked(window, sizes, size),
            LayoutStyle::Floating => Self::floating(window, sizes, size),
        }
    }

    /// The docked tiling. [`compute`](Self::compute) is this layout, so the
    /// tests that describe panels meeting edge to edge stay about docking.
    pub fn compute(window: Rect, sizes: &PanelSizes, size: &Size) -> Self {
        Self::docked(window, sizes, size)
    }

    /// Panels float over a full-bleed canvas. The timeline runs the whole
    /// width at the bottom; the layers panel and the right panel stop above
    /// it. Every panel keeps [`PANEL_GAP`] from the window and from the
    /// others.
    ///
    /// When the window is too small for the gaps, the gaps shrink with it,
    /// so that the panels and the gaps always add up to the window and no
    /// rectangle is ever negative or overlaps another.
    fn floating(window: Rect, sizes: &PanelSizes, size: &Size) -> Self {
        let top = size.top_bar.min(window.height());
        let top_bar = Rect::from_min_max(window.min, pos2(window.right(), window.top() + top));
        let body = Rect::from_min_max(pos2(window.left(), top_bar.bottom()), window.max);

        // Across: a gap, the layers panel, a gap, the canvas, a gap, the
        // right panel, a gap.
        let across = PANEL_GAP.min(body.width() / 4.0);
        let room = (body.width() - 4.0 * across).max(0.0);
        let [left, right] = fit(
            [sizes.left, sizes.right],
            [size.panel_min; 2],
            (room - FLOATING_CLEAR_MIN_WIDTH).max(0.0),
        );
        let left = left.min(room);
        let right = right.min(room - left);

        // Down: a gap, the side panels, a gap, the timeline, a gap.
        let down = PANEL_GAP.min(body.height() / 3.0);
        let shared = (body.height() - 3.0 * down).max(0.0);
        let (lowest, highest) = timeline_heights(shared, size);
        let wanted = if sizes.timeline.is_finite() {
            sizes.timeline
        } else {
            size.timeline
        };
        let timeline_height = wanted.clamp(lowest, highest);
        let side_height = shared - timeline_height;

        let side_top = body.top() + down;
        let left_rect = Rect::from_min_size(
            pos2(body.left() + across, side_top),
            Vec2::new(left, side_height),
        );
        let right_rect = Rect::from_min_size(
            pos2(body.right() - across - right, side_top),
            Vec2::new(right, side_height),
        );
        let timeline = Rect::from_min_max(
            pos2(body.left() + across, left_rect.bottom() + down),
            pos2(body.right() - across, body.bottom() - down),
        );
        let clear = Rect::from_min_max(
            pos2(left_rect.right() + across, side_top),
            pos2(right_rect.left() - across, left_rect.bottom()),
        );

        Self {
            top_bar,
            left: left_rect,
            canvas: body,
            right: right_rect,
            timeline,
            clear,
        }
    }

    /// Lays out `window` for the given panel sizes.
    ///
    /// When the window is too narrow for the panels at their chosen widths,
    /// the right panel gives way first, then the layers panel, each down to
    /// the minimum panel width; after that the canvas shrinks. The stored
    /// sizes are not changed, so the panels return to their widths when the
    /// window grows again.
    ///
    /// The timeline runs edge to edge under both panels and the canvas.
    fn docked(window: Rect, sizes: &PanelSizes, size: &Size) -> Self {
        let top = size.top_bar.min(window.height());
        let top_bar = Rect::from_min_max(window.min, pos2(window.right(), window.top() + top));
        let body = Rect::from_min_max(pos2(window.left(), top_bar.bottom()), window.max);

        let [left, right] = fit(
            [sizes.left, sizes.right],
            [size.panel_min; 2],
            (body.width() - CANVAS_MIN.x).max(0.0),
        );

        let timeline_height = sizes
            .timeline
            .min((body.height() - CANVAS_MIN.y).max(size.timeline_min))
            .min(body.height());
        let timeline =
            Rect::from_min_max(pos2(body.left(), body.bottom() - timeline_height), body.max);
        let upper = Rect::from_min_max(body.min, pos2(body.right(), timeline.top()));

        let left = left.min(upper.width());
        let right = right.min(upper.width() - left);
        let left_rect = Rect::from_min_max(upper.min, pos2(upper.left() + left, upper.bottom()));
        let right_rect = Rect::from_min_max(pos2(upper.right() - right, upper.top()), upper.max);
        let canvas = Rect::from_min_max(
            pos2(left_rect.right(), upper.top()),
            pos2(right_rect.left(), upper.bottom()),
        );

        Self {
            top_bar,
            left: left_rect,
            canvas,
            right: right_rect,
            timeline,
            clear: canvas,
        }
    }

    /// The window with the interface hidden: the top bar, and the canvas
    /// over everything under it, all of it clear. The panels and the
    /// timeline have no room (their rectangles are empty, at the edges
    /// they are on when shown).
    pub fn bare(window: Rect, size: &Size) -> Self {
        let top = size.top_bar.min(window.height());
        let top_bar = Rect::from_min_max(window.min, pos2(window.right(), window.top() + top));
        let body = Rect::from_min_max(pos2(window.left(), top_bar.bottom()), window.max);
        let empty = |at| Rect::from_min_size(at, Vec2::ZERO);
        Self {
            top_bar,
            left: empty(body.left_top()),
            canvas: body,
            right: empty(body.right_top()),
            timeline: empty(body.left_bottom()),
            clear: body,
        }
    }

    /// How far each splitter may be dragged in `window`, given the other
    /// panels at their current sizes. A panel can grow until the canvas is
    /// down to [`CANVAS_MIN`] (docked) or the clear part of it is down to
    /// [`FLOATING_CLEAR_MIN_WIDTH`] (floating).
    pub fn limits(window: Rect, sizes: &PanelSizes, size: &Size) -> PanelLimits {
        Self::limits_for(window, sizes, size, LayoutStyle::Docked)
    }

    /// [`limits`](Self::limits) for one layout style.
    pub fn limits_for(
        window: Rect,
        sizes: &PanelSizes,
        size: &Size,
        style: LayoutStyle,
    ) -> PanelLimits {
        let layout = Self::arrange(window, sizes, size, style);
        let least = match style {
            LayoutStyle::Docked => CANVAS_MIN.x,
            LayoutStyle::Floating => FLOATING_CLEAR_MIN_WIDTH,
        };
        let spare = (layout.clear.width() - least).max(0.0);
        let width = |current: f32| {
            let max = (current + spare).clamp(size.panel_min, size.panel_max);
            size.panel_min..=max
        };
        let body_height = (window.height() - layout.top_bar.height()).max(0.0);
        let timeline = match style {
            LayoutStyle::Docked => {
                size.timeline_min..=(body_height - CANVAS_MIN.y).max(size.timeline_min)
            }
            LayoutStyle::Floating => {
                let shared = body_height - 3.0 * PANEL_GAP.min(body_height / 3.0);
                let (lowest, highest) = timeline_heights(shared, size);
                lowest..=highest
            }
        };
        PanelLimits {
            left: width(layout.left.width()),
            right: width(layout.right.width()),
            timeline,
        }
    }
}

/// The lowest and highest the floating timeline can be when it and the
/// side panels share `shared` points of height.
///
/// The side panels keep [`SIDE_PANEL_MIN_HEIGHT`], so the timeline can be
/// dragged up to what is left, and no lower than its own least height. When
/// the window is too short for both, the two share the height in the
/// proportion of their minimums, and the timeline cannot be dragged at all.
/// The lowest is never above the highest.
fn timeline_heights(shared: f32, size: &Size) -> (f32, f32) {
    let highest = shared - SIDE_PANEL_MIN_HEIGHT;
    if highest >= size.timeline_min {
        (size.timeline_min, highest)
    } else {
        let height = shared * size.timeline_min / (size.timeline_min + SIDE_PANEL_MIN_HEIGHT);
        (height, height)
    }
}

/// Shrinks `wanted` sizes until they fit in `available`, taking from the last
/// entry first and never going below the matching entry of `min`.
fn fit<const N: usize>(wanted: [f32; N], min: [f32; N], available: f32) -> [f32; N] {
    let mut sizes = wanted;
    for i in 0..N {
        sizes[i] = sizes[i].max(min[i]);
    }
    let mut excess = sizes.iter().sum::<f32>() - available;
    for i in (0..N).rev() {
        if excess <= 0.0 {
            break;
        }
        let give = (sizes[i] - min[i]).min(excess).max(0.0);
        sizes[i] -= give;
        excess -= give;
    }
    sizes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(width: f32, height: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(width, height))
    }

    fn size() -> &'static Size {
        &Theme::light().size
    }

    fn area(rect: Rect) -> f32 {
        rect.width() * rect.height()
    }

    fn floating(w: Rect, sizes: &PanelSizes) -> ShellLayout {
        ShellLayout::arrange(w, sizes, size(), LayoutStyle::Floating)
    }

    fn docked(w: Rect, sizes: &PanelSizes) -> ShellLayout {
        ShellLayout::arrange(w, sizes, size(), LayoutStyle::Docked)
    }

    fn vibe() -> PanelSizes {
        PanelSizes {
            chat_open: true,
            ..PanelSizes::default()
        }
    }

    /// Whether two rectangles share any area.
    fn overlap(a: Rect, b: Rect) -> bool {
        a.intersect(b).is_positive()
    }

    #[test]
    fn with_the_interface_hidden_the_canvas_takes_everything_under_the_top_bar() {
        let w = window(1440.0, 900.0);
        let docked = docked(w, &PanelSizes::default());
        let bare = ShellLayout::bare(w, size());
        assert_eq!(bare.top_bar, docked.top_bar);
        let body = Rect::from_min_max(pos2(0.0, bare.top_bar.bottom()), w.max);
        assert_eq!(bare.canvas, body);
        assert_eq!(bare.clear, body);
        for panel in [bare.left, bare.right, bare.timeline] {
            assert!(!panel.is_positive(), "{panel:?} has no room");
            assert!(body.contains_rect(panel), "{panel:?} is inside the window");
        }
        // Even a window with no room at all gives nothing negative.
        let tiny = ShellLayout::bare(window(10.0, 10.0), size());
        assert!(tiny.canvas.width() >= 0.0 && tiny.canvas.height() >= 0.0);
    }

    #[test]
    fn the_parts_tile_the_window() {
        for chat_open in [false, true] {
            let sizes = PanelSizes {
                chat_open,
                ..PanelSizes::default()
            };
            let w = window(1440.0, 900.0);
            let l = ShellLayout::compute(w, &sizes, size());
            let total =
                area(l.top_bar) + area(l.left) + area(l.canvas) + area(l.right) + area(l.timeline);
            assert!((total - area(w)).abs() < 0.5, "chat_open={chat_open}");
            assert_eq!(l.top_bar.height(), size().top_bar);
            assert_eq!(l.left.width(), sizes.left);
            assert_eq!(l.right.width(), sizes.right);
            assert_eq!(l.timeline.height(), sizes.timeline);
            assert_eq!(l.canvas.left(), l.left.right());
            assert_eq!(l.canvas.right(), l.right.left());
            assert_eq!(l.canvas.bottom(), l.timeline.top());
            assert_eq!(l.clear, l.canvas);
        }
    }

    #[test]
    fn the_right_panel_has_the_same_width_on_every_tab() {
        let wide = PanelSizes {
            right: 380.0,
            ..PanelSizes::default()
        };
        for style in LayoutStyle::ALL {
            for sizes in [PanelSizes::default(), wide] {
                for (width, height) in [(1600.0, 900.0), (1000.0, 700.0), (700.0, 500.0)] {
                    let w = window(width, height);
                    let editing = PanelSizes {
                        chat_open: false,
                        ..sizes
                    };
                    let chatting = PanelSizes {
                        chat_open: true,
                        ..sizes
                    };
                    let a = ShellLayout::arrange(w, &editing, size(), style);
                    let b = ShellLayout::arrange(w, &chatting, size(), style);
                    let what = format!("{style:?} {width}x{height} {sizes:?}");
                    // Not just as wide: the same rectangle, so the edge
                    // does not move when the tab changes, and nothing else
                    // moves to make room.
                    assert_eq!(a, b, "{what}");
                }
            }
        }
        // In a window with room the panel is the width it was given.
        let w = window(1600.0, 900.0);
        for style in LayoutStyle::ALL {
            for chat_open in [false, true] {
                let sizes = PanelSizes { chat_open, ..wide };
                let l = ShellLayout::arrange(w, &sizes, size(), style);
                assert_eq!(l.right.width(), 380.0, "{style:?} {chat_open}");
            }
        }
    }

    #[test]
    fn docked_the_timeline_runs_edge_to_edge_under_the_three_columns() {
        for sizes in [PanelSizes::default(), vibe()] {
            let l = docked(window(1600.0, 900.0), &sizes);
            assert_eq!(l.timeline.left(), 0.0);
            assert_eq!(l.timeline.right(), 1600.0);
            assert_eq!(l.timeline.bottom(), 900.0);
            // Nothing sits beside it, and the columns end where it begins.
            assert_eq!(l.left.bottom(), l.timeline.top());
            assert_eq!(l.right.bottom(), l.timeline.top());
            assert_eq!(l.right.right(), 1600.0);
            assert_eq!(l.right.top(), l.top_bar.bottom());
        }
    }

    #[test]
    fn a_narrow_window_squeezes_the_right_panel_first_and_keeps_the_canvas() {
        let sizes = PanelSizes {
            left: 300.0,
            right: 300.0,
            chat_open: true,
            ..PanelSizes::default()
        };
        // Room for the panels at their widths and the canvas at its least.
        let l = ShellLayout::compute(window(920.0, 800.0), &sizes, size());
        assert_eq!(l.right.width(), 300.0);
        assert_eq!(l.left.width(), 300.0);
        assert_eq!(l.canvas.width(), CANVAS_MIN.x);

        // Narrower: the right panel is at its least and the layers panel
        // gives the rest.
        let l = ShellLayout::compute(window(740.0, 800.0), &sizes, size());
        assert_eq!(l.right.width(), size().panel_min);
        assert_eq!(l.left.width(), 220.0);
        assert_eq!(l.canvas.width(), CANVAS_MIN.x);

        // Much narrower: both panels at their minimum, the canvas takes the rest.
        let l = ShellLayout::compute(window(600.0, 800.0), &sizes, size());
        assert_eq!(l.right.width(), size().panel_min);
        assert_eq!(l.left.width(), size().panel_min);
        assert_eq!(l.canvas.width(), 200.0);
    }

    #[test]
    fn a_tiny_window_never_produces_negative_or_overlapping_rects() {
        for style in LayoutStyle::ALL {
            for sizes in [PanelSizes::default(), vibe()] {
                for w in [0.0, 1.0, 20.0, 50.0, 300.0, 500.0, 960.0] {
                    for h in [0.0, 1.0, 20.0, 50.0, 100.0, 300.0, 600.0] {
                        let l = ShellLayout::arrange(window(w, h), &sizes, size(), style);
                        let what = format!("{style:?} {w}x{h}");
                        let all = [l.top_bar, l.left, l.canvas, l.right, l.timeline, l.clear];
                        for rect in all {
                            assert!(rect.width() >= 0.0 && rect.height() >= 0.0, "{what}");
                            assert!(!rect.any_nan(), "{what}");
                        }
                        // The panels never overlap one another, or the bar.
                        let panels = [l.top_bar, l.left, l.right, l.timeline];
                        for (i, a) in panels.iter().enumerate() {
                            for b in &panels[i + 1..] {
                                assert!(!overlap(*a, *b), "{what}: {a:?} over {b:?}");
                            }
                        }
                        // Everything stays inside the window and the canvas
                        // holds the clear area.
                        for rect in [l.left, l.right, l.timeline, l.clear] {
                            assert!(window(w, h).expand(0.01).contains_rect(rect), "{what}");
                        }
                        assert!(l.canvas.expand(0.01).contains_rect(l.clear), "{what}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_short_window_shrinks_the_timeline() {
        let sizes = PanelSizes {
            timeline: 600.0,
            ..PanelSizes::default()
        };
        let l = ShellLayout::compute(window(1440.0, 700.0), &sizes, size());
        assert_eq!(l.canvas.height(), CANVAS_MIN.y);
        assert_eq!(l.timeline.height(), 700.0 - size().top_bar - CANVAS_MIN.y);
    }

    #[test]
    fn limits_stop_a_panel_where_the_canvas_would_get_too_small() {
        let sizes = PanelSizes::default();
        let w = window(1000.0, 800.0);
        let limits = ShellLayout::limits(w, &sizes, size());
        let canvas = 1000.0 - sizes.left - sizes.right;
        assert_eq!(*limits.left.start(), size().panel_min);
        assert_eq!(*limits.left.end(), sizes.left + canvas - CANVAS_MIN.x);
        assert_eq!(
            *limits.timeline.end(),
            800.0 - size().top_bar - CANVAS_MIN.y
        );
        // In a huge window the fixed maximum applies.
        let limits = ShellLayout::limits(window(4000.0, 2000.0), &sizes, size());
        assert_eq!(*limits.right.end(), size().panel_max);
    }

    #[test]
    fn the_right_limits_are_the_same_on_every_tab() {
        // Whichever tab shows, the panel may grow until the canvas is down
        // to its least, in both layouts, so the widest it can be is the same.
        let w = window(1000.0, 800.0);
        let left = PanelSizes::default().left;
        for (style, widest) in [
            (LayoutStyle::Docked, 1000.0 - left - CANVAS_MIN.x),
            (
                LayoutStyle::Floating,
                1000.0 - 4.0 * PANEL_GAP - left - FLOATING_CLEAR_MIN_WIDTH,
            ),
        ] {
            for sizes in [PanelSizes::default(), vibe()] {
                let limits = ShellLayout::limits_for(w, &sizes, size(), style);
                assert_eq!(*limits.right.start(), size().panel_min, "{style:?}");
                assert_eq!(*limits.right.end(), widest, "{style:?} {sizes:?}");
            }
        }
    }

    #[test]
    fn odd_saved_sizes_are_repaired() {
        let odd = PanelSizes {
            left: f32::NAN,
            right: -40.0,
            timeline: f32::INFINITY,
            chat_open: true,
        };
        let fixed = odd.sanitized(size());
        assert_eq!(fixed.left, PanelSizes::default().left);
        assert_eq!(fixed.right, size().panel_min);
        assert_eq!(fixed.timeline, PanelSizes::default().timeline);
        assert!(fixed.chat_open);
        let huge = PanelSizes {
            right: 9000.0,
            ..PanelSizes::default()
        };
        assert_eq!(huge.sanitized(size()).right, size().panel_max);
        let unreadable = PanelSizes {
            right: f32::NAN,
            ..PanelSizes::default()
        };
        assert_eq!(
            unreadable.sanitized(size()).right,
            PanelSizes::default().right
        );
    }

    #[test]
    fn an_old_width_for_the_chat_that_is_not_a_number_is_ignored() {
        let saved = |right: f32, chat: Option<f32>| {
            PanelSizes::from(SavedPanelSizes {
                right,
                chat,
                ..SavedPanelSizes::default()
            })
        };
        assert_eq!(saved(264.0, Some(360.0)).right, 360.0);
        assert_eq!(saved(400.0, Some(360.0)).right, 400.0);
        assert_eq!(saved(264.0, None).right, 264.0);
        assert_eq!(saved(264.0, Some(f32::NAN)).right, 264.0);
        assert_eq!(saved(264.0, Some(f32::INFINITY)).right, 264.0);
        // The panel's own width is the one that is not a number.
        assert_eq!(saved(f32::NAN, Some(360.0)).right, 360.0);
        assert!(
            saved(f32::NAN, None).right.is_nan(),
            "repaired by sanitized"
        );
    }

    #[test]
    fn floating_panels_keep_a_gap_and_the_canvas_is_full_bleed() {
        for sizes in [PanelSizes::default(), vibe()] {
            let w = window(1440.0, 900.0);
            let l = floating(w, &sizes);
            let gap = PANEL_GAP;
            assert_eq!(
                l.canvas,
                Rect::from_min_max(pos2(0.0, size().top_bar), w.max)
            );
            // A gap from the window all round.
            assert_eq!(l.left.left(), gap);
            assert_eq!(l.left.top(), size().top_bar + gap);
            assert_eq!(l.right.top(), size().top_bar + gap);
            assert_eq!(w.right() - l.right.right(), gap);
            assert_eq!(w.bottom() - l.timeline.bottom(), gap);
            // And between the panels: beside the canvas and above the timeline.
            assert_eq!(l.clear.left() - l.left.right(), gap);
            assert_eq!(l.right.left() - l.clear.right(), gap);
            assert_eq!(l.timeline.top() - l.left.bottom(), gap);
            assert_eq!(l.timeline.top() - l.right.bottom(), gap);
            assert_eq!(l.left.height(), l.right.height());
            assert!(l.clear.width() >= FLOATING_CLEAR_MIN_WIDTH);
            assert!(l.clear.height() >= CANVAS_MIN.y);
        }
    }

    #[test]
    fn the_floating_timeline_runs_the_whole_width() {
        for sizes in [PanelSizes::default(), vibe()] {
            let w = window(1440.0, 900.0);
            let l = floating(w, &sizes);
            // From the left gap to the right gap, under both side panels.
            assert_eq!(l.timeline.left(), PANEL_GAP);
            assert_eq!(l.timeline.right(), w.right() - PANEL_GAP);
            assert_eq!(l.timeline.left(), l.left.left());
            assert_eq!(l.timeline.right(), l.right.right());
            assert_eq!(l.timeline.height(), sizes.timeline);
            assert!(l.timeline.width() > l.clear.width());
        }
    }

    #[test]
    fn the_floating_side_panels_stop_above_the_timeline() {
        let w = window(1440.0, 900.0);
        let l = floating(w, &PanelSizes::default());
        assert!(l.left.bottom() < l.timeline.top());
        assert!(l.right.bottom() < l.timeline.top());
        assert_eq!(l.left.bottom(), l.right.bottom());
        // The clear area is what is between them and above the timeline.
        assert_eq!(l.clear.top(), l.left.top());
        assert_eq!(l.clear.bottom(), l.left.bottom());
        assert!(!overlap(l.left, l.timeline) && !overlap(l.right, l.timeline));
        // The side panels got what the timeline did not take.
        let shared = 900.0 - size().top_bar - 3.0 * PANEL_GAP;
        assert_eq!(l.left.height(), shared - size().timeline);
    }

    #[test]
    fn the_floating_timeline_gives_way_to_keep_the_side_panels_usable() {
        // A timeline dragged very tall in a short window.
        let sizes = PanelSizes {
            timeline: 900.0,
            ..PanelSizes::default()
        };
        let w = window(1000.0, 600.0);
        let l = floating(w, &sizes);
        assert_eq!(l.left.height(), SIDE_PANEL_MIN_HEIGHT);
        assert_eq!(l.right.height(), SIDE_PANEL_MIN_HEIGHT);
        assert_eq!(
            l.timeline.height(),
            600.0 - size().top_bar - 3.0 * PANEL_GAP - SIDE_PANEL_MIN_HEIGHT
        );
        // The splitter stops there too.
        let limits = ShellLayout::limits_for(w, &sizes, size(), LayoutStyle::Floating);
        assert_eq!(*limits.timeline.start(), size().timeline_min);
        assert_eq!(*limits.timeline.end(), l.timeline.height());
        // The timeline never goes below its least height while there is room.
        let small = PanelSizes {
            timeline: 10.0,
            ..PanelSizes::default()
        };
        assert_eq!(floating(w, &small).timeline.height(), size().timeline_min);
    }

    #[test]
    fn a_window_too_short_for_both_shares_the_height_and_locks_the_timeline() {
        let w = window(1000.0, 300.0);
        let l = floating(w, &PanelSizes::default());
        let shared = 300.0 - size().top_bar - 3.0 * PANEL_GAP;
        assert!(shared < SIDE_PANEL_MIN_HEIGHT + size().timeline_min);
        assert!((l.left.height() + l.timeline.height() - shared).abs() < 0.01);
        assert!(l.left.height() > 0.0 && l.timeline.height() > 0.0);
        let limits =
            ShellLayout::limits_for(w, &PanelSizes::default(), size(), LayoutStyle::Floating);
        assert!(limits.timeline.start() <= limits.timeline.end());
        // Neither range may make the splitter's clamp panic, however short
        // the window is.
        for h in [0.0, 10.0, 44.0, 100.0, 200.0, 300.0, 400.0, 600.0] {
            for style in LayoutStyle::ALL {
                let limits = ShellLayout::limits_for(
                    window(900.0, h),
                    &PanelSizes::default(),
                    size(),
                    style,
                );
                assert!(limits.timeline.start() <= limits.timeline.end(), "{h}");
                assert!(limits.left.start() <= limits.left.end(), "{h}");
                assert!(limits.right.start() <= limits.right.end(), "{h}");
            }
        }
    }

    #[test]
    fn a_narrow_floating_window_squeezes_the_right_panel_first() {
        let sizes = PanelSizes {
            left: 300.0,
            right: 400.0,
            ..PanelSizes::default()
        };
        // Four gaps and the least clear width leave 576 for the two panels.
        let l = floating(window(960.0, 700.0), &sizes);
        assert_eq!(l.left.width(), 300.0);
        assert_eq!(l.right.width(), 276.0);
        assert_eq!(l.clear.width(), FLOATING_CLEAR_MIN_WIDTH);
        // Much narrower: both at their least, and the gap in the middle shrinks.
        let l = floating(window(700.0, 700.0), &sizes);
        assert_eq!(l.left.width(), size().panel_min);
        assert_eq!(l.right.width(), size().panel_min);
        assert_eq!(l.clear.width(), 700.0 - 4.0 * PANEL_GAP - 400.0);
        // The timeline still spans everything.
        assert_eq!(l.timeline.width(), 700.0 - 2.0 * PANEL_GAP);
    }

    #[test]
    fn the_floating_timeline_splitter_sits_in_the_gap_above_it() {
        // The grab area of the timeline's top edge must not reach the side
        // panels, or the panels' own edges could not be grabbed.
        let l = floating(window(1440.0, 900.0), &PanelSizes::default());
        let grab = size().splitter_grab;
        assert!(l.timeline.top() - grab / 2.0 >= l.left.bottom());
        assert!(l.timeline.top() - grab / 2.0 >= l.right.bottom());
    }

    #[test]
    fn menus_offer_docked_first() {
        use crate::commands::CommandId;
        let offered: Vec<CommandId> = CommandId::ALL
            .iter()
            .copied()
            .filter(|id| matches!(id, CommandId::LayoutDocked | CommandId::LayoutFloating))
            .collect();
        assert_eq!(
            offered,
            [CommandId::LayoutDocked, CommandId::LayoutFloating]
        );
    }

    #[test]
    fn fit_takes_from_the_last_entry_first() {
        assert_eq!(
            fit([300.0, 300.0, 400.0], [200.0; 3], 900.0),
            [300.0, 300.0, 300.0]
        );
        assert_eq!(
            fit([300.0, 300.0, 400.0], [200.0; 3], 650.0),
            [250.0, 200.0, 200.0]
        );
        assert_eq!(
            fit([300.0, 300.0, 0.0], [200.0, 200.0, 0.0], 100.0),
            [200.0, 200.0, 0.0]
        );
        assert_eq!(fit([300.0, 400.0], [200.0; 2], 600.0), [300.0, 300.0]);
    }
}
