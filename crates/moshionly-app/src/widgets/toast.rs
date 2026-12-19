//! Toasts: short messages that appear over the canvas and fade away.

use egui::{Align2, Area, Context, Id, Order, Sense, Stroke, Vec2};

use super::paint;
use crate::theme::{Theme, icons};

/// What kind of message a toast carries. It decides the icon and its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastKind {
    /// Neutral information.
    #[default]
    Info,
    /// Something worked.
    Success,
    /// Something needs attention.
    Warning,
    /// Something failed.
    Error,
}

/// One message.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    /// The kind of message.
    pub kind: ToastKind,
    /// The text, ideally one short sentence.
    pub text: String,
    /// How long it stays, in seconds.
    pub duration: f64,
}

impl Toast {
    /// A neutral message shown for six seconds.
    pub fn info(text: impl Into<String>) -> Self {
        Self::new(ToastKind::Info, text)
    }

    /// A success message.
    pub fn success(text: impl Into<String>) -> Self {
        Self::new(ToastKind::Success, text)
    }

    /// A warning. It stays until it is dismissed, like an error.
    pub fn warning(text: impl Into<String>) -> Self {
        Self {
            duration: f64::INFINITY,
            ..Self::new(ToastKind::Warning, text)
        }
    }

    /// An error. It stays until it is dismissed.
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            duration: f64::INFINITY,
            ..Self::new(ToastKind::Error, text)
        }
    }

    fn new(kind: ToastKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            duration: 6.0,
        }
    }
}

/// One toast on screen, and whether its extra lines are open.
#[derive(Clone, Debug)]
struct ShownToast {
    toast: Toast,
    /// When it was first shown, in seconds. `None` until the first frame.
    shown: Option<f64>,
    /// The message is longer than four lines and the rest is open.
    expanded: bool,
}

/// The queue of toasts currently on screen.
///
/// Keep one in the app, [`push`](Self::push) messages into it from anywhere,
/// and call [`show`](Self::show) once per frame.
#[derive(Clone, Debug, Default)]
pub struct Toasts {
    items: Vec<ShownToast>,
}

/// Most toasts shown at once; older ones are dropped.
const MAX_VISIBLE: usize = 4;
/// Seconds a toast takes to fade out at the end of its life.
const FADE: f64 = 0.25;

impl Toasts {
    /// Adds a message.
    pub fn push(&mut self, toast: Toast) {
        self.items.push(ShownToast {
            toast,
            shown: None,
            expanded: false,
        });
        if self.items.len() > MAX_VISIBLE {
            let extra = self.items.len() - MAX_VISIBLE;
            self.items.drain(..extra);
        }
    }

    /// Takes away the messages that say exactly `text`, such as a "working
    /// on it" that is no longer true.
    pub fn dismiss(&mut self, text: &str) {
        self.items.retain(|item| item.toast.text != text);
    }

    /// The messages currently queued, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &Toast> {
        self.items.iter().map(|item| &item.toast)
    }

    /// True when nothing is queued.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Rewrites the text of the toasts not drawn yet with `reword`.
    pub fn reword_new(&mut self, reword: impl Fn(&str) -> String) {
        for item in self.items.iter_mut().filter(|item| item.shown.is_none()) {
            item.toast.text = reword(&item.toast.text);
        }
    }

    /// True when a toast was added that has not been drawn yet. The shell
    /// asks for one more frame then, since messages are often added after
    /// the toasts were drawn for the frame.
    pub fn has_new(&self) -> bool {
        self.items.iter().any(|item| item.shown.is_none())
    }

    /// Seconds from `now` until the toasts look different, so a frame is
    /// needed: zero while one fades out, the time until the next fade
    /// begins while an info toast counts down, and `None` when every toast
    /// waits to be closed. egui fades a new toast in by itself.
    fn next_change(&self, now: f64) -> Option<f64> {
        self.items
            .iter()
            .filter(|item| item.toast.duration.is_finite())
            .map(|item| {
                let start = item.shown.unwrap_or(now);
                (start + item.toast.duration - FADE - now).max(0.0)
            })
            .min_by(f64::total_cmp)
    }

    /// Drops the toasts whose time is up at `now` (seconds).
    pub fn expire(&mut self, now: f64) {
        self.items.retain(|item| {
            item.shown.is_none_or(|start| {
                !item.toast.duration.is_finite() || now - start < item.toast.duration
            })
        });
    }

    /// Draws the queue as a stack centred on `anchor`, growing upwards, and
    /// drops expired toasts. `anchor` is usually a point near the bottom of
    /// the canvas. A toast wraps onto at most four lines, then offers
    /// "Show details". Errors and warnings stay until the close button.
    pub fn show(&mut self, ctx: &Context, anchor: egui::Pos2) {
        let now = ctx.input(|i| i.time);
        self.expire(now);
        if self.items.is_empty() {
            return;
        }
        let theme = Theme::of_ctx(ctx);
        let c = &theme.color;
        let gap = theme.space.md;
        let width = theme.size.toast_width;
        let pad = theme.space.lg;
        let text_width = width - pad * 2.0 - theme.size.icon - 28.0;
        let mut dismissed = None;
        let mut toggle = None;
        let mut y = anchor.y;

        // Newest sits closest to the anchor.
        for index in (0..self.items.len()).rev() {
            let item = &mut self.items[index];
            let start = *item.shown.get_or_insert(now);
            let opacity = if item.toast.duration.is_finite() {
                let remaining = item.toast.duration - (now - start);
                (remaining / FADE).clamp(0.0, 1.0) as f32
            } else {
                1.0
            };
            let rows = if item.expanded { 12 } else { 4 };
            let galley = ctx.fonts_mut(|fonts| {
                let mut job = egui::text::LayoutJob::simple(
                    item.toast.text.clone(),
                    theme.body(),
                    c.text,
                    text_width.max(0.0),
                );
                job.wrap.max_rows = rows;
                job.wrap.overflow_character = Some('…');
                fonts.layout_job(job)
            });
            let truncated = !item.expanded && galley.elided;
            let extra = if truncated || item.expanded {
                18.0
            } else {
                0.0
            };
            let height = (galley.size().y + pad * 2.0 + extra).max(36.0);
            y -= height;
            let origin = egui::pos2(anchor.x - width / 2.0, y);
            y -= gap;

            let toast_text = item.toast.text.clone();
            let kind = item.toast.kind;
            let expanded = item.expanded;
            Area::new(Id::unique(("moshionly-toast", index)))
                .order(Order::Foreground)
                .fixed_pos(origin)
                .interactable(true)
                .show(ctx, |ui| {
                    ui.set_opacity(opacity);
                    let (icon, ink) = match kind {
                        ToastKind::Info => (icons::INFO, c.text_secondary),
                        ToastKind::Success => (icons::CHECK_CIRCLE, c.success),
                        ToastKind::Warning => (icons::WARNING, c.warning),
                        ToastKind::Error => (icons::X_CIRCLE, c.danger),
                    };
                    let outline = if kind == ToastKind::Error {
                        Stroke::new(1.0, c.danger)
                    } else {
                        Stroke::new(1.0, c.border)
                    };
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
                    response_info(ui, rect, &toast_text);
                    paint::shadows(ui.painter(), rect, theme.radius.md, &theme.shadow.float);
                    paint::panel(ui.painter(), rect, theme.radius.md, c.raised, outline);
                    icons::paint(
                        ui.painter(),
                        egui::pos2(
                            rect.left() + pad + theme.size.icon / 2.0,
                            rect.top() + pad + 8.0,
                        ),
                        icon,
                        theme.size.icon,
                        ink,
                    );
                    let close = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - pad - 16.0, rect.top() + pad - 2.0),
                        Vec2::splat(16.0),
                    );
                    let close_response =
                        ui.interact(close, ui.scope_id().with("close"), Sense::click());
                    icons::paint(
                        ui.painter(),
                        close.center(),
                        icons::X,
                        12.0,
                        c.text_secondary,
                    );
                    if close_response.clicked() {
                        dismissed = Some(index);
                    }
                    let text_rect = egui::Rect::from_min_max(
                        egui::pos2(rect.left() + pad + theme.size.icon + 8.0, rect.top() + pad),
                        egui::pos2(close.left() - 4.0, rect.top() + pad + galley.size().y),
                    );
                    ui.painter().galley(text_rect.min, galley, c.text);
                    if truncated || expanded {
                        let link = if expanded {
                            "Hide details"
                        } else {
                            "Show details"
                        };
                        let link_rect = egui::Rect::from_min_max(
                            egui::pos2(text_rect.left(), text_rect.bottom() + 2.0),
                            egui::pos2(text_rect.right(), text_rect.bottom() + 18.0),
                        );
                        let link_response =
                            ui.interact(link_rect, ui.scope_id().with("details"), Sense::click());
                        paint::text_in(
                            ui,
                            link_rect,
                            Align2::LEFT_CENTER,
                            link,
                            theme.small(),
                            c.accent_text,
                        );
                        if link_response.clicked() {
                            toggle = Some(index);
                        }
                    }
                });
        }

        if let Some(index) = dismissed {
            self.items.remove(index);
            ctx.request_repaint();
        } else if let Some(index) = toggle {
            self.items[index].expanded = !self.items[index].expanded;
            ctx.request_repaint();
        }
        // Frames only while something moves: a message waiting to be
        // closed costs nothing.
        match self.next_change(now) {
            Some(wait) if wait <= 0.0 => ctx.request_repaint(),
            Some(wait) => ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait)),
            None => {}
        }
    }
}

fn response_info(ui: &egui::Ui, rect: egui::Rect, text: &str) {
    let response = ui.interact(rect, ui.scope_id().with("body"), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Status, true, text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queue_keeps_only_the_newest() {
        let mut toasts = Toasts::default();
        for n in 0..7 {
            toasts.push(Toast::info(format!("message {n}")));
        }
        let texts: Vec<_> = toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["message 3", "message 4", "message 5", "message 6"]);
    }

    #[test]
    fn a_message_can_be_taken_away_by_its_text() {
        let mut toasts = Toasts::default();
        toasts.push(Toast::info("Working on it…"));
        toasts.push(Toast::info("Done"));
        toasts.dismiss("Working on it…");
        let texts: Vec<_> = toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["Done"]);
    }

    #[test]
    fn toasts_expire_after_their_duration() {
        let mut toasts = Toasts::default();
        toasts.push(Toast::info("short"));
        toasts.push(Toast::error("long"));
        // Not shown yet: nothing expires.
        toasts.expire(1000.0);
        assert_eq!(toasts.iter().count(), 2);
        for item in &mut toasts.items {
            item.shown = Some(10.0);
        }
        toasts.expire(15.9);
        assert_eq!(toasts.iter().count(), 2);
        toasts.expire(16.1);
        assert_eq!(toasts.iter().count(), 1);
        assert_eq!(toasts.iter().next().unwrap().kind, ToastKind::Error);
        // Errors stay until they are dismissed.
        toasts.expire(100.0);
        assert_eq!(toasts.iter().count(), 1);
    }

    #[test]
    fn only_moving_toasts_ask_for_frames() {
        let mut toasts = Toasts::default();
        assert_eq!(toasts.next_change(0.0), None);
        // An error or a warning waits to be closed: no frames at all.
        toasts.push(Toast::error("broken"));
        toasts.push(Toast::warning("careful"));
        assert!(toasts.has_new());
        for item in &mut toasts.items {
            item.shown = Some(10.0);
        }
        assert!(!toasts.has_new());
        // Only toasts not drawn yet are reworded.
        toasts.push(Toast::info("new"));
        toasts.reword_new(|text| text.to_uppercase());
        let texts: Vec<_> = toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["broken", "careful", "NEW"]);
        toasts.items.pop();
        assert_eq!(toasts.next_change(10.0), None);
        assert_eq!(toasts.next_change(500.0), None);

        // An info toast counts down: one frame when its fade begins.
        toasts.push(Toast::info("saved"));
        toasts.items.last_mut().unwrap().shown = Some(20.0);
        let wait = toasts.next_change(20.0).unwrap();
        assert!((wait - (6.0 - FADE)).abs() < 1e-9, "{wait}");
        let wait = toasts.next_change(24.0).unwrap();
        assert!((wait - (2.0 - FADE)).abs() < 1e-9, "{wait}");
        // While it fades out, every frame.
        assert_eq!(toasts.next_change(25.8), Some(0.0));
        // Once it has gone, the error is all that is left: no frames.
        toasts.expire(26.1);
        assert_eq!(toasts.iter().count(), 2);
        assert_eq!(toasts.next_change(26.1), None);
    }
}
