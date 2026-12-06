//! Rulers along the top and left of the canvas, and the guides pulled out
//! of them.
//!
//! The rulers count in pixels from a point the caller chooses (the top-left
//! corner of the scene being worked on), with a tick spacing that follows the
//! zoom: [`ticks`] picks it. The viewport draws them, and the guide lines,
//! from plain geometry in world coordinates; what a guide *is* (a line of a
//! scene, saved in the file) is the caller's business.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use egui::{
    Color32, Galley, Painter, Pos2, Rect, Shape, Stroke, Ui, epaint::TextShape, pos2, vec2,
};
pub use moshionly_core::model::GuideAxis;

use super::camera::Camera;
use crate::{
    theme::Theme,
    widgets::{numeric::format_value, paint},
};

/// How far a guide is drawn past the edge of its scene, in screen points,
/// so that one on the edge itself can still be seen and grabbed.
pub const GUIDE_OVERHANG: f32 = 24.0;

/// How close, in screen points, the pointer must be to a guide to grab it.
pub const GUIDE_REACH: f32 = 4.0;

/// The least distance between two numbers on a ruler, in screen points.
const LABEL_SPACING: f32 = 64.0;

/// The most ticks one ruler draws, whatever the window size.
const MAX_TICKS: i64 = 2000;

/// A guide line to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct GuideLine {
    /// Which way it runs.
    pub axis: GuideAxis,
    /// Where it is, in world coordinates: the x of a vertical guide, the y
    /// of a horizontal one.
    pub at: f32,
    /// The stretch it covers across, in world coordinates: the edges of
    /// its scene. It is drawn a little past them.
    pub span: [f32; 2],
    /// Whether the guide is selected.
    pub selected: bool,
}

impl GuideLine {
    /// The guide on screen: its two ends, past the edges of its scene by
    /// [`GUIDE_OVERHANG`].
    pub fn to_screen(&self, camera: &Camera, viewport: Rect) -> [Pos2; 2] {
        let reach = |world: f32| match self.axis {
            GuideAxis::Vertical => camera.world_to_screen(viewport, pos2(self.at, world)),
            GuideAxis::Horizontal => camera.world_to_screen(viewport, pos2(world, self.at)),
        };
        let (from, to) = (reach(self.span[0]), reach(self.span[1]));
        match self.axis {
            GuideAxis::Vertical => [
                from - vec2(0.0, GUIDE_OVERHANG),
                to + vec2(0.0, GUIDE_OVERHANG),
            ],
            GuideAxis::Horizontal => [
                from - vec2(GUIDE_OVERHANG, 0.0),
                to + vec2(GUIDE_OVERHANG, 0.0),
            ],
        }
    }

    /// How far, in screen points, the screen position `screen` is from the
    /// guide, or `None` when it is past the guide's ends.
    pub fn distance_to(&self, camera: &Camera, viewport: Rect, screen: Pos2) -> Option<f32> {
        let [a, b] = self.to_screen(camera, viewport);
        let (across, along, (low, high)) = match self.axis {
            GuideAxis::Vertical => (screen.x - a.x, screen.y, (a.y, b.y)),
            GuideAxis::Horizontal => (screen.y - a.y, screen.x, (a.x, b.x)),
        };
        (low.min(high)..=low.max(high))
            .contains(&along)
            .then_some(across.abs())
    }
}

/// The rulers and guides of a viewport.
#[derive(Clone, Debug)]
pub struct Rulers<'a> {
    /// The part of the viewport the rulers frame: they run along its top and
    /// left edges. For a canvas that panels float over this is the part
    /// between them.
    pub area: Rect,
    /// Whether the rulers themselves are drawn. The guides are drawn either
    /// way.
    pub visible: bool,
    /// The world point the numbers count from.
    pub origin: Pos2,
    /// The part of the canvas to mark on the rulers, usually the selection.
    pub extent: Option<Rect>,
    /// The guide lines to draw.
    pub guides: &'a [GuideLine],
    /// Whether guides can be grabbed, and new ones pulled out of the rulers.
    /// Off while guides are locked or another tool is busy with the canvas.
    pub editable: bool,
}

impl Rulers<'_> {
    /// The thickness of the strips: nothing while the rulers are hidden.
    pub fn thickness(&self, theme: &Theme) -> f32 {
        if self.visible {
            theme.size.canvas_ruler
        } else {
            0.0
        }
    }

    /// The strip along the top, beside the corner.
    pub fn top_strip(&self, theme: &Theme) -> Rect {
        let t = self.thickness(theme);
        Rect::from_min_max(
            self.area.min + vec2(t, 0.0),
            pos2(self.area.right(), self.area.top() + t),
        )
    }

    /// The strip along the left edge, under the corner.
    pub fn left_strip(&self, theme: &Theme) -> Rect {
        let t = self.thickness(theme);
        Rect::from_min_max(
            self.area.min + vec2(0.0, t),
            pos2(self.area.left() + t, self.area.bottom()),
        )
    }

    /// The part of the area that is the canvas itself, not the rulers.
    pub fn inside(&self, theme: &Theme) -> Rect {
        let t = self.thickness(theme);
        Rect::from_min_max(self.area.min + vec2(t, t), self.area.max)
    }

    /// Whether a guide let go with the pointer at `screen` is taken off:
    /// the pointer is on a ruler or outside the canvas.
    pub fn takes_off(&self, theme: &Theme, screen: Pos2) -> bool {
        !self.inside(theme).contains(screen)
    }

    /// The guide nearest to `screen` within [`GUIDE_REACH`], by its index.
    /// None while guides cannot be grabbed, and on the rulers themselves.
    pub fn guide_at(
        &self,
        theme: &Theme,
        camera: &Camera,
        viewport: Rect,
        screen: Pos2,
    ) -> Option<usize> {
        if !self.editable || !self.inside(theme).contains(screen) {
            return None;
        }
        self.guides
            .iter()
            .enumerate()
            .filter_map(|(index, guide)| {
                guide
                    .distance_to(camera, viewport, screen)
                    .filter(|gap| *gap <= GUIDE_REACH)
                    .map(|gap| (index, gap))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }
}

/// How a ruler is divided: a numbered tick every `step`, with `parts`
/// divisions between two numbered ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ticks {
    /// The distance between numbered ticks, in pixels of the design.
    pub step: f64,
    /// How many divisions there are between two numbered ticks.
    pub parts: u32,
}

impl Ticks {
    /// The distance between two ticks of any size.
    pub fn minor(self) -> f64 {
        self.step / f64::from(self.parts)
    }
}

/// The tick spacing for a zoom: numbered ticks at the first of 1, 2, 5, 10,
/// 20, 50 … pixels that leaves at least [`LABEL_SPACING`] screen points
/// between them, divided in 10, 4 or 5 so that every tick lands on a round
/// number.
pub fn ticks(zoom: f32) -> Ticks {
    let wanted = f64::from(LABEL_SPACING) / f64::from(zoom.max(1e-6));
    let power = wanted.log10().floor();
    let base = 10f64.powf(power);
    // The round numbers from `base` on, with how each is divided.
    let (step, parts) = [(1.0, 10), (2.0, 4), (5.0, 5), (10.0, 10)]
        .into_iter()
        .map(|(factor, parts)| (factor * base, parts))
        .find(|(step, _)| *step >= wanted * (1.0 - 1e-9))
        .unwrap_or((10.0 * base, 10));
    Ticks { step, parts }
}

/// One tick of a ruler: where it is as a number, and how important.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    /// The number on the ruler.
    pub number: f64,
    /// 0 for a numbered tick, 1 for the one in the middle of two of them
    /// when there is one, 2 for the rest.
    pub rank: u8,
}

/// The ticks of `ticks` between the numbers `from` and `to`, in order.
pub fn ticks_between(ticks: Ticks, from: f64, to: f64) -> Vec<Tick> {
    if !(from.is_finite() && to.is_finite()) || to < from {
        return Vec::new();
    }
    let minor = ticks.minor();
    let first = (from / minor).ceil() as i64;
    let last = ((to / minor).floor() as i64).min(first + MAX_TICKS);
    let parts = i64::from(ticks.parts);
    (first..=last)
        .map(|k| Tick {
            number: k as f64 * minor,
            rank: if k.rem_euclid(parts) == 0 {
                0
            } else if parts % 2 == 0 && k.rem_euclid(parts) == parts / 2 {
                1
            } else {
                2
            },
        })
        .collect()
}

/// Draws the guide lines, over the artboards.
pub(super) fn paint_guides(ui: &Ui, viewport: Rect, camera: &Camera, rulers: &Rulers<'_>) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let painter = ui.painter_at(rulers.inside(theme).intersect(viewport));
    for guide in rulers.guides {
        let [from, to] = guide.to_screen(camera, viewport);
        let (color, width) = if guide.selected {
            (c.accent, 2.0)
        } else {
            (c.ruler_guide, 1.0)
        };
        let crisp = |p: Pos2| match guide.axis {
            GuideAxis::Vertical => pos2(p.x.floor() + 0.5, p.y),
            GuideAxis::Horizontal => pos2(p.x, p.y.floor() + 0.5),
        };
        painter.line_segment([crisp(from), crisp(to)], Stroke::new(width, color));
    }
}

/// Which ruler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// The one along the top, which counts along x.
    Top,
    /// The one down the left edge, which counts along y.
    Left,
}

/// Draws the two rulers and the square where they meet.
pub(super) fn paint_strips(ui: &Ui, viewport: Rect, camera: &Camera, rulers: &Rulers<'_>) {
    if !rulers.visible {
        return;
    }
    let theme = Theme::of(ui);
    let c = &theme.color;
    let painter = ui.painter_at(rulers.area.intersect(viewport));
    let top = rulers.top_strip(theme);
    let left = rulers.left_strip(theme);
    let corner = Rect::from_min_max(rulers.area.min, pos2(left.right(), top.bottom()));
    for strip in [top, left, corner] {
        painter.rect_filled(strip, 0.0, c.surface);
    }
    let extent = rulers.extent.filter(|extent| extent.is_finite());
    for side in [Side::Top, Side::Left] {
        paint_ruler(ui, &painter, viewport, camera, rulers, side, extent);
    }
    // Hairlines where the rulers meet the canvas.
    let hairline = Stroke::new(1.0, c.border);
    painter.hline(corner.left()..=top.right(), top.bottom() - 0.5, hairline);
    painter.vline(left.right() - 0.5, corner.top()..=left.bottom(), hairline);
}

/// A number written on a ruler.
struct Label {
    galley: Arc<Galley>,
    /// Where the galley is painted from.
    pos: Pos2,
    /// The room it takes.
    rect: Rect,
}

/// One ruler: the mark of the extent, the ticks and the numbers.
fn paint_ruler(
    ui: &Ui,
    painter: &Painter,
    viewport: Rect,
    camera: &Camera,
    rulers: &Rulers<'_>,
    side: Side,
    extent: Option<Rect>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let (strip, origin) = match side {
        Side::Top => (rulers.top_strip(theme), rulers.origin.x),
        Side::Left => (rulers.left_strip(theme), rulers.origin.y),
    };
    if !strip.is_positive() {
        return;
    }
    // Numbers cut off at the ends of the ruler, not drawn over the corner.
    let painter = &painter.with_clip_rect(strip);
    // Where a world coordinate is along the ruler, and back.
    let to_screen = |world: f32| match side {
        Side::Top => camera.world_to_screen(viewport, pos2(world, 0.0)).x,
        Side::Left => camera.world_to_screen(viewport, pos2(0.0, world)).y,
    };
    let to_world = |screen: f32| match side {
        Side::Top => camera.screen_to_world(viewport, pos2(screen, 0.0)).x,
        Side::Left => camera.screen_to_world(viewport, pos2(0.0, screen)).y,
    };
    let (low, high) = match side {
        Side::Top => (strip.left(), strip.right()),
        Side::Left => (strip.top(), strip.bottom()),
    };
    let scale = ticks(camera.zoom);
    let decimals = decimals_for(scale.minor());
    let font = theme.caption();
    let write = |number: f64, color: Color32| {
        paint::line(ui, &format_value(number, decimals), font.clone(), color)
    };
    // The room a number takes along the ruler, set against a tick: before
    // it (towards smaller coordinates) or after it.
    let label = |galley: Arc<Galley>, at: f32, before: bool| -> Label {
        let along = galley.size().x;
        let from = if before { at - 3.0 - along } else { at + 3.0 };
        match side {
            Side::Top => {
                let pos = pos2(from, strip.top() + 2.0);
                Label {
                    rect: Rect::from_min_size(pos, galley.size()),
                    galley,
                    pos,
                }
            }
            // Down the side the text is turned to read upwards, from its
            // lower end.
            Side::Left => {
                let size = galley.size();
                let pos = pos2(strip.left() + 2.0, from + size.x);
                Label {
                    rect: Rect::from_min_max(
                        pos2(pos.x, pos.y - size.x),
                        pos2(pos.x + size.y, pos.y),
                    ),
                    galley,
                    pos,
                }
            }
        }
    };

    // The extent of the selection: a band, a line at each end, and the
    // numbers of the ends outside them.
    let mut ends: Vec<Label> = Vec::new();
    if let Some(extent) = extent {
        let world = match side {
            Side::Top => [extent.left(), extent.right()],
            Side::Left => [extent.top(), extent.bottom()],
        };
        let [a, b] = world.map(to_screen);
        let band = match side {
            Side::Top => {
                Rect::from_min_max(pos2(a, strip.top()), pos2(b.max(a + 1.0), strip.bottom()))
            }
            Side::Left => {
                Rect::from_min_max(pos2(strip.left(), a), pos2(strip.right(), b.max(a + 1.0)))
            }
        };
        painter.rect_filled(band.intersect(strip), 0.0, c.accent.gamma_multiply(0.22));
        let [start, end] = world.map(|world| f64::from(world - origin));
        ends.push(label(write(start, c.accent_text), a, true));
        ends.push(label(write(end, c.accent_text), b.max(a + 1.0), false));
    }

    let tick = Stroke::new(1.0, c.border_strong);
    let mut numbers: Vec<Label> = Vec::new();
    let (from, to) = (
        f64::from(to_world(low) - origin),
        f64::from(to_world(high) - origin),
    );
    for found in ticks_between(scale, from, to) {
        let at = to_screen(origin + found.number as f32);
        if !(low..=high).contains(&at) {
            continue;
        }
        let length = match found.rank {
            0 => theme.size.canvas_ruler,
            1 => 8.0,
            _ => 4.0,
        };
        let at = at.floor() + 0.5;
        match side {
            Side::Top => painter.vline(at, strip.bottom() - length..=strip.bottom(), tick),
            Side::Left => painter.hline(strip.right() - length..=strip.right(), at, tick),
        };
        if found.rank == 0 {
            // Towards the top of the screen down the side, so that the text
            // starts at the tick and reads away from it.
            let number = label(
                write(found.number, c.text_secondary),
                at,
                side == Side::Left,
            );
            let clashes = ends
                .iter()
                .any(|end| end.rect.expand(5.0).intersects(number.rect));
            if !clashes {
                numbers.push(number);
            }
        }
    }

    // The ends of the extent, over everything.
    if let Some(extent) = extent {
        let line = Stroke::new(1.0, c.accent);
        let world = match side {
            Side::Top => [extent.left(), extent.right()],
            Side::Left => [extent.top(), extent.bottom()],
        };
        for at in world.map(to_screen) {
            let at = at.floor() + 0.5;
            match side {
                Side::Top => painter.vline(at, strip.y_range(), line),
                Side::Left => painter.hline(strip.x_range(), at, line),
            };
        }
    }
    for Label { galley, pos, .. } in numbers.into_iter().chain(ends) {
        let shape = TextShape::new(paint::snap(pos), galley, Color32::PLACEHOLDER);
        painter.add(Shape::Text(match side {
            Side::Top => shape,
            Side::Left => shape.with_angle(-FRAC_PI_2),
        }));
    }
}

/// How many decimals the numbers need at this spacing between ticks.
fn decimals_for(minor: f64) -> usize {
    if minor >= 1.0 - 1e-9 {
        0
    } else {
        (-minor.log10()).ceil().max(0.0) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_get_further_apart_as_the_zoom_goes_down() {
        // At 100% a number every 100 pixels leaves 100 points: the first of
        // 1, 2, 5, 10, 20, 50, 100 with at least 64.
        assert_eq!(
            ticks(1.0),
            Ticks {
                step: 100.0,
                parts: 10
            }
        );
        assert_eq!(
            ticks(0.5),
            Ticks {
                step: 200.0,
                parts: 4
            }
        );
        assert_eq!(
            ticks(0.25),
            Ticks {
                step: 500.0,
                parts: 5
            }
        );
        assert_eq!(
            ticks(0.1),
            Ticks {
                step: 1000.0,
                parts: 10
            }
        );
        assert_eq!(
            ticks(0.02),
            Ticks {
                step: 5000.0,
                parts: 5
            }
        );
    }

    #[test]
    fn numbers_get_closer_as_the_zoom_goes_up() {
        assert_eq!(
            ticks(2.0),
            Ticks {
                step: 50.0,
                parts: 5
            }
        );
        assert_eq!(
            ticks(8.0),
            Ticks {
                step: 10.0,
                parts: 10
            }
        );
        // Past a pixel per tick: tenths of a pixel.
        let close = ticks(256.0);
        assert_eq!(
            close,
            Ticks {
                step: 0.5,
                parts: 5
            }
        );
        assert!((close.minor() - 0.1).abs() < 1e-12);
    }

    #[test]
    fn every_zoom_leaves_room_for_the_numbers_and_the_ticks() {
        let mut zoom = crate::viewport::MIN_ZOOM;
        while zoom <= crate::viewport::MAX_ZOOM {
            let scale = ticks(zoom);
            let numbers = scale.step as f32 * zoom;
            assert!(numbers >= LABEL_SPACING - 0.01, "zoom {zoom}: {numbers}");
            assert!(numbers < LABEL_SPACING * 2.6, "zoom {zoom}: {numbers}");
            let ticks_apart = scale.minor() as f32 * zoom;
            assert!(ticks_apart >= 4.0, "zoom {zoom}: ticks {ticks_apart} apart");
            zoom *= 1.07;
        }
    }

    #[test]
    fn ticks_between_two_numbers_say_how_big_they_are() {
        let scale = Ticks {
            step: 100.0,
            parts: 10,
        };
        let found = ticks_between(scale, -25.0, 105.0);
        let numbers: Vec<f64> = found.iter().map(|tick| tick.number).collect();
        assert_eq!(
            numbers,
            [
                -20.0, -10.0, 0.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0
            ]
        );
        let ranks: Vec<u8> = found.iter().map(|tick| tick.rank).collect();
        assert_eq!(ranks, [2, 2, 0, 2, 2, 2, 2, 1, 2, 2, 2, 2, 0]);
        // A division in 4 has a middle tick, in 5 it has none.
        let by_four = ticks_between(
            Ticks {
                step: 200.0,
                parts: 4,
            },
            0.0,
            200.0,
        );
        assert_eq!(
            by_four.iter().map(|tick| tick.rank).collect::<Vec<_>>(),
            [0, 2, 1, 2, 0]
        );
        let by_five = ticks_between(
            Ticks {
                step: 500.0,
                parts: 5,
            },
            0.0,
            500.0,
        );
        assert_eq!(
            by_five.iter().map(|tick| tick.rank).collect::<Vec<_>>(),
            [0, 2, 2, 2, 2, 0]
        );
        // Nothing for an empty or broken range.
        assert!(ticks_between(scale, 10.0, 0.0).is_empty());
        assert!(ticks_between(scale, f64::NAN, 5.0).is_empty());
        assert!(ticks_between(scale, 0.0, f64::INFINITY).is_empty());
    }

    #[test]
    fn a_ruler_never_draws_an_unbounded_number_of_ticks() {
        let scale = ticks(1.0);
        let found = ticks_between(scale, 0.0, 1e12);
        assert!(found.len() as i64 <= MAX_TICKS + 1);
    }

    #[test]
    fn numbers_show_the_decimals_the_spacing_needs() {
        assert_eq!(decimals_for(10.0), 0);
        assert_eq!(decimals_for(1.0), 0);
        assert_eq!(decimals_for(0.5), 1);
        assert_eq!(decimals_for(0.1), 1);
        assert_eq!(decimals_for(0.05), 2);
    }

    fn rulers(guides: &[GuideLine]) -> Rulers<'_> {
        Rulers {
            area: Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0)),
            visible: true,
            origin: Pos2::ZERO,
            extent: None,
            guides,
            editable: true,
        }
    }

    #[test]
    fn a_guide_is_found_by_the_pointer_near_it_and_not_past_its_ends() {
        let theme = Theme::light();
        // The camera looks at the world origin, which is at the middle of
        // the viewport, 200 across and 150 down, at 100%.
        let camera = Camera::default();
        let viewport = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
        let guides = [
            // On screen: x 100, from y 100 to 200.
            GuideLine {
                axis: GuideAxis::Vertical,
                at: -100.0,
                span: [-50.0, 50.0],
                selected: false,
            },
            // On screen: y 150, from x 100 to 300.
            GuideLine {
                axis: GuideAxis::Horizontal,
                at: 0.0,
                span: [-100.0, 100.0],
                selected: false,
            },
        ];
        let rulers = rulers(&guides);
        let find = |x: f32, y: f32| rulers.guide_at(theme, &camera, viewport, pos2(x, y));
        // Within 4 points of the vertical guide, and not further.
        assert_eq!(find(103.0, 120.0), Some(0));
        assert_eq!(find(96.0, 120.0), Some(0));
        assert_eq!(find(106.0, 120.0), None);
        // It is drawn 24 points past the ends of its span, and no further.
        assert_eq!(find(100.0, 80.0), Some(0));
        assert_eq!(find(100.0, 226.0), None);
        assert_eq!(find(100.0, 40.0), None);
        // The horizontal one.
        assert_eq!(find(250.0, 153.0), Some(1));
        assert_eq!(find(250.0, 160.0), None);
        assert_eq!(find(80.0, 150.0), Some(1));
        // Where they cross, the nearer one wins.
        assert_eq!(find(101.0, 152.0), Some(0));
        assert_eq!(find(103.0, 151.0), Some(1));
        // Not on the rulers, where a drag pulls out a new guide.
        assert_eq!(find(100.0, 10.0), None);
        assert_eq!(find(10.0, 150.0), None);
    }

    #[test]
    fn guides_cannot_be_grabbed_while_they_are_not_editable() {
        let theme = Theme::light();
        let camera = Camera::default();
        let viewport = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
        let guides = [GuideLine {
            axis: GuideAxis::Vertical,
            at: 0.0,
            span: [-100.0, 100.0],
            selected: false,
        }];
        let mut rulers = rulers(&guides);
        assert_eq!(
            rulers.guide_at(theme, &camera, viewport, pos2(200.0, 150.0)),
            Some(0)
        );
        rulers.editable = false;
        assert_eq!(
            rulers.guide_at(theme, &camera, viewport, pos2(200.0, 150.0)),
            None
        );
    }

    #[test]
    fn the_strips_frame_the_area_and_hidden_rulers_take_no_room() {
        let theme = Theme::light();
        let mut rulers = rulers(&[]);
        let t = theme.size.canvas_ruler;
        assert_eq!(
            rulers.top_strip(theme),
            Rect::from_min_max(pos2(t, 0.0), pos2(400.0, t))
        );
        assert_eq!(
            rulers.left_strip(theme),
            Rect::from_min_max(pos2(0.0, t), pos2(t, 300.0))
        );
        assert_eq!(
            rulers.inside(theme),
            Rect::from_min_max(pos2(t, t), pos2(400.0, 300.0))
        );
        // A guide let go on a ruler or off the canvas is taken off.
        assert!(rulers.takes_off(theme, pos2(100.0, t - 1.0)));
        assert!(rulers.takes_off(theme, pos2(t - 1.0, 100.0)));
        assert!(rulers.takes_off(theme, pos2(500.0, 100.0)));
        assert!(!rulers.takes_off(theme, pos2(100.0, 100.0)));
        rulers.visible = false;
        assert_eq!(rulers.inside(theme), rulers.area);
        assert!(!rulers.takes_off(theme, pos2(1.0, 1.0)));
        assert!(rulers.takes_off(theme, pos2(-1.0, 1.0)));
    }
}
