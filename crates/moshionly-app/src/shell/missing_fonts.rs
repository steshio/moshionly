//! Fonts the project uses that this computer does not have: a notice over
//! the canvas while editing, and the Replace fonts dialog it opens.
//!
//! The renderer draws a missing font's text in Inter and says so only in
//! its warnings, which a person used to meet on the last screen of an
//! export. The notice says it as soon as the project is open, and the
//! dialog puts one font in the place of each missing one across the whole
//! project, as a single undo step.

use egui::{
    Align2, Context, Id, Margin, Order, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, Vec2,
    pos2, vec2,
};
use moshionly_render::FontFamily;

use super::{Shell, tool_bar::tool_bar_rect};
use crate::{
    editor::fonts::{self, FontUse, Replacement},
    theme::{Theme, icons},
    widgets::{
        ButtonKind, Dropdown, FontLists, FontPicker, IconButton, ModalFrame, TextButton, Toast,
        modal_footer, popup_frame,
    },
};

/// How many layers the replacement touches, in words.
fn layers_in_words(layers: usize) -> String {
    if layers == 1 {
        "1 layer".to_owned()
    } else {
        format!("{layers} layers")
    }
}

/// What the notice says for `families` missing families.
pub(super) fn notice_text(families: usize) -> String {
    if families == 1 {
        "1 font is missing".to_owned()
    } else {
        format!("{families} fonts are missing")
    }
}

/// Where the notice's bottom middle is: `gap` above the tool bar, which
/// sits at the bottom of `clear`, the part of the canvas the panels leave
/// clear.
fn notice_anchor(clear: Rect, theme: &Theme) -> egui::Pos2 {
    let bar = tool_bar_rect(clear, theme);
    pos2(bar.center().x, bar.top() - theme.space.md)
}

/// One missing font in the dialog, and what takes its place.
struct ReplaceRow {
    /// The font that is missing.
    used: FontUse,
    /// The family and weight that take its place, once chosen.
    with: Option<(String, u16)>,
}

/// The Replace fonts dialog while it is open.
pub(super) struct ReplaceFonts {
    rows: Vec<ReplaceRow>,
    /// Every family that can be used, with its weights.
    families: Vec<FontFamily>,
}

impl ReplaceFonts {
    /// A dialog for `missing`, offering `families`.
    fn new(missing: Vec<FontUse>, families: Vec<FontFamily>) -> Self {
        Self {
            rows: missing
                .into_iter()
                .map(|used| ReplaceRow { used, with: None })
                .collect(),
            families,
        }
    }

    /// The replacements chosen so far.
    fn chosen(&self) -> Vec<Replacement> {
        self.rows
            .iter()
            .filter_map(|row| {
                let (family, weight) = row.with.as_ref()?;
                Some(Replacement {
                    family: row.used.family.clone(),
                    weight: row.used.weight,
                    with_family: family.clone(),
                    with_weight: *weight,
                })
            })
            .collect()
    }
}

/// What the dialog asked for.
enum Action {
    Replace,
    Close,
}

impl Shell {
    /// The fonts the open project uses that this computer does not have.
    fn missing_fonts(&mut self) -> Vec<FontUse> {
        let used = self.editor.fonts_used();
        let library = self.editor.renderer().fonts();
        fonts::missing(&used, |family| library.has_family(family))
    }

    /// How many families the open project uses that this computer does not
    /// have.
    pub fn missing_font_count(&mut self) -> usize {
        fonts::family_count(&self.missing_fonts())
    }

    /// Opens the Replace fonts dialog, when fonts are missing.
    pub fn open_replace_fonts(&mut self) {
        let missing = self.missing_fonts();
        if missing.is_empty() {
            return;
        }
        let library = self.editor.renderer().fonts().clone();
        let families = self.inspector.families(&library).to_vec();
        self.replace_fonts = Some(ReplaceFonts::new(missing, families));
    }

    /// Whether the Replace fonts dialog is open.
    pub fn is_replacing_fonts(&self) -> bool {
        self.replace_fonts.is_some()
    }

    /// A strip over the bottom of the canvas, just above the tool bar and
    /// between the panels, while the project uses fonts this computer
    /// lacks. It has the way to the Replace fonts dialog, and can be hidden
    /// until the fonts that are missing change. Returns where it is, when
    /// it shows, for the toasts to stack above.
    ///
    /// It is down there, not along the top, because a scene's name sits
    /// above the scene's top left corner: a strip over the top of the canvas
    /// covers the name of any scene that is narrow or near the middle.
    pub(super) fn fonts_notice(&mut self, ctx: &Context, clear: Rect) -> Option<Rect> {
        let families = fonts::families_used(&self.missing_fonts());
        if families.is_empty() {
            self.fonts_notice_hidden.clear();
            return None;
        }
        if self.fonts_notice_hidden == families {
            return None;
        }
        let theme = Theme::of_ctx(ctx);
        let c = &theme.color;
        let (mut replace, mut hide) = (false, false);
        let text = notice_text(families.len());
        let names = families.join(", ");
        let shown = egui::Area::new(Id::unique("missing-fonts-notice"))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(notice_anchor(clear, theme))
            .show(ctx, |ui| {
                let frame = popup_frame(ui).inner_margin(Margin::symmetric(
                    theme.space.md as i8,
                    theme.space.xs as i8,
                ));
                frame.show(ui, |ui| {
                    ui.set_max_width((clear.width() - 2.0 * theme.space.lg).max(120.0));
                    ui.horizontal(|ui| {
                        let (icon, _) =
                            ui.allocate_exact_size(Vec2::splat(theme.size.icon), Sense::hover());
                        icons::paint(ui.painter(), icon.center(), icons::WARNING, 14.0, c.warning);
                        ui.label(RichText::new(&text).font(theme.body()).color(c.text))
                            .on_hover_text(format!(
                                "{names}. Their text is drawn in Inter until they are replaced."
                            ));
                        replace = ui
                            .add(TextButton::new("Replace fonts…").kind(ButtonKind::Quiet))
                            .clicked();
                        hide = ui
                            .add(IconButton::new(icons::X).tooltip("Hide this"))
                            .clicked();
                    });
                });
            });
        if replace {
            self.open_replace_fonts();
        } else if hide {
            self.fonts_notice_hidden = families;
            return None;
        }
        Some(shown.response.rect)
    }

    /// Draws the Replace fonts dialog, when it is open.
    pub(super) fn replace_fonts_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.replace_fonts.take() else {
            return;
        };
        let library = self.editor.renderer().fonts().clone();
        let mut action = None;
        let recent = self.inspector.recent_fonts().to_vec();
        let samples = self.inspector.samples_mut();
        let shown = ModalFrame::new("Replace fonts")
            .width(520.0)
            .show(ctx, |ui| {
                action = dialog_body(ui, &mut dialog, &recent, samples, &library);
            });
        if shown.close_requested && action.is_none() {
            action = Some(Action::Close);
        }
        match action {
            None => self.replace_fonts = Some(dialog),
            Some(Action::Close) => {}
            Some(Action::Replace) => {
                let edits = fonts::replace_fonts(self.editor.document(), &dialog.chosen());
                if edits.is_empty() {
                    return;
                }
                let layers = edits.len();
                match self.editor.apply("Replace fonts", &edits) {
                    Ok(_) => self.toasts.push(Toast::success(format!(
                        "Replaced fonts on {}.",
                        layers_in_words(layers)
                    ))),
                    Err(error) => self.toasts.push(Toast::error(error.problem.message)),
                }
            }
        }
    }
}

/// The dialog's words, a replacement for each missing font, and its buttons.
fn dialog_body(
    ui: &mut Ui,
    dialog: &mut ReplaceFonts,
    recent: &[String],
    samples: &mut crate::widgets::FontSamples,
    library: &moshionly_render::FontLibrary,
) -> Option<Action> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let mut action = None;
    ui.label(
        RichText::new(
            "These fonts are not installed on this computer, so their text is drawn in Inter. \
             Choose a font to use in place of each one.",
        )
        .font(theme.body())
        .color(c.text_secondary),
    );
    ui.add_space(theme.space.xs);

    let installed: Vec<&str> = dialog.families.iter().map(|f| f.name.as_str()).collect();
    let mut picked: Option<(usize, String)> = None;
    let mut weighed: Option<(usize, u16)> = None;
    ScrollArea::vertical()
        .max_height(300.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = theme.space.md;
            for (index, row) in dialog.rows.iter().enumerate() {
                ui.push_id(index, |ui| {
                    // Every row is laid out in the same three places, so the
                    // fields line up whichever rows have a weight.
                    let height = theme.size.control * 1.6;
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                    let weight_width = 112.0;
                    let across = |left: f32, right: f32| {
                        Rect::from_min_max(
                            pos2(left, rect.center().y - theme.size.control / 2.0),
                            pos2(right, rect.center().y + theme.size.control / 2.0),
                        )
                    };
                    let label_rect = Rect::from_min_size(rect.min, vec2(190.0, height));
                    let weight_rect = across(rect.right() - weight_width, rect.right());
                    let picker_rect = across(
                        label_rect.right() + theme.space.md,
                        weight_rect.left() - theme.space.md,
                    );

                    ui.scope_builder(UiBuilder::new().max_rect(label_rect), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(theme.space.xxs);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&row.used.family)
                                    .font(theme.body_medium())
                                    .color(c.text),
                            )
                            .truncate(),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                fonts::weight_name(row.used.weight),
                                layers_in_words(row.used.layers)
                            ))
                            .font(theme.small())
                            .color(c.text_secondary),
                        );
                    });

                    let name = format!(
                        "Replacement for {}, {}",
                        row.used.family,
                        fonts::weight_name(row.used.weight)
                    );
                    let chosen = row.with.as_ref().map_or("", |(family, _)| family.as_str());
                    ui.scope_builder(UiBuilder::new().max_rect(picker_rect), |ui| {
                        let lists = FontLists {
                            installed: &installed,
                            recent,
                            in_project: &[],
                        };
                        let response = FontPicker::new(&name, chosen, lists)
                            .placeholder("Choose a font")
                            .samples(samples, library)
                            .show(ui);
                        if let Some(family) = response.chosen {
                            picked = Some((index, family));
                        }
                    });

                    if let Some((family, weight)) = &row.with {
                        let mut weights: Vec<u16> = dialog
                            .families
                            .iter()
                            .find(|f| f.name.eq_ignore_ascii_case(family))
                            .map(|f| f.weights.clone())
                            .unwrap_or_default();
                        if !weights.contains(weight) {
                            weights.push(*weight);
                            weights.sort_unstable();
                        }
                        let names: Vec<String> =
                            weights.iter().map(|w| fonts::weight_name(*w)).collect();
                        let options: Vec<(u16, &str)> = weights
                            .iter()
                            .copied()
                            .zip(names.iter().map(String::as_str))
                            .collect();
                        let mut value = *weight;
                        let label = format!("Weight of the replacement for {}", row.used.family);
                        ui.scope_builder(UiBuilder::new().max_rect(weight_rect), |ui| {
                            if Dropdown::new(&mut value, &label, &options)
                                .show(ui)
                                .changed()
                            {
                                weighed = Some((index, value));
                            }
                        });
                    }
                });
            }
        });
    drop(installed);
    if let Some((index, family)) = picked {
        let weights = dialog
            .families
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(&family))
            .map(|f| f.weights.clone())
            .unwrap_or_default();
        let row = &mut dialog.rows[index];
        let weight = fonts::nearest_weight(&weights, row.used.weight);
        row.with = Some((family, weight));
    }
    if let Some((index, weight)) = weighed
        && let Some((_, current)) = &mut dialog.rows[index].with
    {
        *current = weight;
    }

    let ready = !dialog.chosen().is_empty();
    modal_footer(ui, |ui| {
        if ui
            .add_enabled(ready, TextButton::primary("Replace"))
            .clicked()
        {
            action = Some(Action::Replace);
        }
        if ui.add(TextButton::new("Cancel")).clicked() {
            action = Some(Action::Close);
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_counts_families() {
        assert_eq!(notice_text(1), "1 font is missing");
        assert_eq!(notice_text(3), "3 fonts are missing");
        assert_eq!(layers_in_words(1), "1 layer");
        assert_eq!(layers_in_words(4), "4 layers");
    }
}
