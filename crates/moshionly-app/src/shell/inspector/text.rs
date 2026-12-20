//! The Design tab's sections for text and images.

use egui::{RichText, Ui};
use moshionly_core::model::{AutoSize, ImageFit, OverrideProperty, TextAlign, TextCase};
use moshionly_core::{NodeType, io};
use serde_json::{Value, json};

use super::{
    Bind, PickerSeen, numeric,
    overrides::{Typed, content_field},
};
use crate::{
    editor::{
        assets::is_data_uri,
        fonts::{self, weight_name},
        inspect::{Inspected, Shared, image_of, set_all, text_of, tidy},
    },
    theme::{Theme, icons},
    widgets::{
        ButtonKind, Dropdown, FontLists, FontPicker, NumericResponse, TextButton, control_row,
        pair, property_row, section, segmented_mixed,
    },
};

const ALIGNS: [(TextAlign, &str); 3] = [
    (TextAlign::Left, "Left"),
    (TextAlign::Center, "Center"),
    (TextAlign::Right, "Right"),
];

const CASES: [(TextCase, &str); 4] = [
    (TextCase::Original, "As typed"),
    (TextCase::Upper, "UPPER CASE"),
    (TextCase::Lower, "lower case"),
    (TextCase::Title, "Title Case"),
];

const SIZING: [(AutoSize, &str); 3] = [
    (AutoSize::WidthAndHeight, "Auto width"),
    (AutoSize::Height, "Auto height"),
    (AutoSize::Fixed, "Fixed size"),
];

const FITS: [(ImageFit, &str); 3] = [
    (ImageFit::Cover, "Fill"),
    (ImageFit::Contain, "Fit"),
    (ImageFit::Stretch, "Stretch"),
];

/// A value as the document's JSON.
fn value_of<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// A change to text.
enum TextChange {
    /// The font picker's arrow keys are on this family.
    FontPreview(String),
    /// The font picker chose this family.
    FontChosen(String),
    /// The font picker closed without a choice.
    FontCancelled,
    Weight(u16),
    Number(NumericResponse, &'static str, &'static str, f64),
    Align(TextAlign),
    Case(TextCase),
    Sizing(AutoSize),
    /// The words were typed into the field (inside a copy of a component).
    Content(Typed),
}

/// Font, size, spacing, alignment and case of the selected text.
pub(super) fn text_section(ui: &mut Ui, bind: &mut Bind<'_>, inspected: &Inspected<'_>) {
    let ids = inspected.ids_where(|node| node.node_type() == NodeType::Text);
    let read = |field: fn(&moshionly_core::model::TextLayer) -> f64| {
        inspected.number(|node| text_of(node).map(field))
    };
    let (Some(size), Some(line), Some(spacing)) = (
        read(|t| t.font_size),
        read(|t| t.line_height),
        read(|t| t.letter_spacing),
    ) else {
        return;
    };
    let family = inspected.read(|node| text_of(node).map(|t| t.font.family.clone()));
    let weight = inspected.read(|node| text_of(node).map(|t| t.font.weight));
    let align = inspected.read(|node| text_of(node).map(|t| t.align));
    let case = inspected.read(|node| text_of(node).map(|t| t.case));
    let sizing = inspected.read(|node| text_of(node).map(|t| t.auto_size));
    // Inside a copy of a component the words are typed in the panel, and
    // the box is the main's: no Resizing.
    let inside = bind.marks.is_inside();
    let content = inspected.read(|node| text_of(node).map(|t| t.content.clone()));
    let marks = &bind.marks;

    // The families the renderer can draw, looked up once.
    if bind.state.families.is_empty() {
        bind.state.families = bind.editor.renderer().fonts().families();
    }
    // The fonts the project uses, as the picker offers them near the top.
    let project = fonts::families_used(&bind.editor.fonts_used());
    let library = bind.editor.renderer().fonts().clone();
    let families = &bind.state.families;
    let installed: Vec<&str> = families.iter().map(|f| f.name.as_str()).collect();
    let current_family = family.as_ref().map_or("Inter", |f| f.value().as_str());
    let mut weights: Vec<u16> = families
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case(current_family))
        .map(|f| f.weights.clone())
        .unwrap_or_default();
    let current_weight = weight.as_ref().map_or(400, |w| *w.value());
    if !weights.contains(&current_weight) {
        weights.push(current_weight);
        weights.sort_unstable();
    }
    let weight_names: Vec<String> = weights.iter().map(|w| weight_name(*w)).collect();
    let weight_options: Vec<(u16, &str)> = weights
        .iter()
        .copied()
        .zip(weight_names.iter().map(String::as_str))
        .collect();
    let mut weight_value = current_weight;
    let mut align_value = align.as_ref().map_or(TextAlign::Left, |a| *a.value());
    let mut case_value = case.as_ref().map_or(TextCase::Original, |c| *c.value());
    let mut sizing_value = sizing
        .as_ref()
        .map_or(AutoSize::WidthAndHeight, |s| *s.value());

    let mut changes: Vec<TextChange> = Vec::new();
    let mut picker = None;
    let mut open = bind.state.open.text;
    let samples = &mut bind.state.samples;
    let recent_fonts = bind.state.recent_fonts.as_slice();
    section(
        ui,
        "Text",
        &mut open,
        |_| {},
        |ui| {
            // The words, when one text layer is selected inside a copy: the
            // canvas does not type into a copy.
            let theme = Theme::of(ui);
            if inside && let Some(Shared::Same(words)) = &content {
                marks.mark(ui, &[OverrideProperty::Content], |ui| {
                    ui.add_space(theme.space.xs);
                    let typed = content_field(ui, words, "Text");
                    ui.add_space(theme.space.sm);
                    changes.push(TextChange::Content(typed));
                });
            }
            marks.mark(ui, &[OverrideProperty::Font], |ui| {
                control_row(ui, |ui| {
                    let lists = FontLists {
                        installed: &installed,
                        recent: recent_fonts,
                        in_project: &project,
                    };
                    let picked = FontPicker::new("Font", current_family, lists)
                        .icon(icons::TEXT_AA)
                        .mixed(family.as_ref().is_some_and(|f| f.is_mixed()))
                        .samples(samples, &library)
                        .show(ui);
                    picker = Some(PickerSeen {
                        frame: ui.ctx().cumulative_frame_nr(),
                        field: picked.response.rect,
                        panel: picked.panel,
                    });
                    if let Some(name) = picked.preview {
                        changes.push(TextChange::FontPreview(name));
                    }
                    if let Some(name) = picked.chosen {
                        changes.push(TextChange::FontChosen(name));
                    } else if picked.cancelled {
                        changes.push(TextChange::FontCancelled);
                    }
                });
            });
            let mut weighed = false;
            let mut sized = None;
            // Weight gets the whole row: "Semibold · 600" does not fit in half of it.
            marks.mark(ui, &[OverrideProperty::Font], |ui| {
                control_row(ui, |ui| {
                    weighed = Dropdown::new(&mut weight_value, "Weight", &weight_options)
                        .mixed(weight.as_ref().is_some_and(|w| w.is_mixed()))
                        .show(ui)
                        .changed();
                });
            });
            marks.mark(ui, &[OverrideProperty::FontSize], |ui| {
                control_row(ui, |ui| {
                    sized = Some(numeric(ui, &size, "Font size", |f| {
                        f.icon(icons::TEXT_T).silent_unit("px").range(1.0..=4096.0)
                    }));
                });
            });
            if weighed {
                changes.push(TextChange::Weight(weight_value));
            }
            if let Some((response, value)) = sized {
                changes.push(TextChange::Number(
                    response,
                    "font_size",
                    "Change font size",
                    value,
                ));
            }
            let (mut first, mut second) = (None, None);
            marks.mark(
                ui,
                &[
                    OverrideProperty::LineHeight,
                    OverrideProperty::LetterSpacing,
                ],
                |ui| {
                    control_row(ui, |ui| {
                        pair(
                            ui,
                            |ui| {
                                first = Some(numeric(ui, &line, "Line height", |f| {
                                    f.icon(icons::ROWS).unit("%").range(1.0..=1000.0)
                                }));
                            },
                            |ui| {
                                second = Some(numeric(ui, &spacing, "Letter spacing", |f| {
                                    f.icon(icons::ARROWS_HORIZONTAL).unit("%").step(0.5)
                                }));
                            },
                        );
                    });
                },
            );
            if let Some((response, value)) = first {
                changes.push(TextChange::Number(
                    response,
                    "line_height",
                    "Change line height",
                    value,
                ));
            }
            if let Some((response, value)) = second {
                changes.push(TextChange::Number(
                    response,
                    "letter_spacing",
                    "Change letter spacing",
                    value,
                ));
            }
            marks.mark(ui, &[OverrideProperty::Alignment], |ui| {
                control_row(ui, |ui| {
                    let mixed = align.as_ref().is_some_and(|a| a.is_mixed());
                    if segmented_mixed(ui, &mut align_value, &ALIGNS, mixed).changed() {
                        changes.push(TextChange::Align(align_value));
                    }
                });
            });
            marks.mark(ui, &[OverrideProperty::Case], |ui| {
                property_row(ui, "Case", |ui| {
                    if Dropdown::new(&mut case_value, "Letter case", &CASES)
                        .mixed(case.as_ref().is_some_and(|c| c.is_mixed()))
                        .show(ui)
                        .changed()
                    {
                        changes.push(TextChange::Case(case_value));
                    }
                });
            });
            if !inside {
                property_row(ui, "Resizing", |ui| {
                    if Dropdown::new(&mut sizing_value, "Text resizing", &SIZING)
                        .mixed(sizing.as_ref().is_some_and(|s| s.is_mixed()))
                        .show(ui)
                        .changed()
                    {
                        changes.push(TextChange::Sizing(sizing_value));
                    }
                });
            }
        },
    );
    bind.state.open.text = open;
    // Drawn this frame, or not at all if the section is folded: the
    // picker's open panel is watched for being gone (see `watch_font_preview`).
    if picker.is_some() {
        bind.state.font_picker = picker;
    }
    for change in changes {
        match change {
            TextChange::FontPreview(name) => bind.preview_font(&ids, &name),
            TextChange::FontChosen(name) => bind.choose_font(&ids, &name),
            TextChange::FontCancelled => bind.cancel_font_preview(),
            TextChange::Weight(weight) => {
                bind.apply(
                    "Change font",
                    &set_all(&ids, "font", json!({ "weight": weight })),
                );
            }
            TextChange::Number(response, field, summary, value) => {
                bind.field(&response, summary, || set_all(&ids, field, tidy(value)));
            }
            TextChange::Align(align) => {
                bind.apply("Align text", &set_all(&ids, "align", value_of(&align)));
            }
            TextChange::Case(case) => {
                bind.apply("Change case", &set_all(&ids, "case", value_of(&case)));
            }
            TextChange::Content(typed) => {
                bind.continuous(typed.changed, typed.finished, "Change text", || {
                    set_all(&ids, "content", typed.text.clone())
                });
            }
            TextChange::Sizing(sizing) => {
                // Text that hugged its words keeps the box it was drawn in.
                let mut edits = bind.editor.settle_edits(&ids, false);
                edits.extend(set_all(&ids, "auto_size", value_of(&sizing)));
                bind.apply("Change resizing", &edits);
            }
        }
    }
}

/// Where the selected images come from, and how they fill their box.
pub(super) fn image_section(ui: &mut Ui, bind: &mut Bind<'_>, inspected: &Inspected<'_>) {
    let ids = inspected.ids_where(|node| node.node_type() == NodeType::Image);
    // Borrowed, not copied: an embedded image's source can be megabytes.
    let source = inspected.read(|node| image_of(node).map(|i| i.source.as_str()));
    let fit = inspected.read(|node| image_of(node).map(|i| i.fit));
    let (Some(source), Some(fit)) = (source, fit) else {
        return;
    };
    let (shown, about) = if source.is_mixed() {
        (
            "Several images".to_owned(),
            "The selected layers show different images.".to_owned(),
        )
    } else {
        (source_name(source.value()), source_details(source.value()))
    };
    let mut fit_value = *fit.value();
    let mut fitted = false;
    let mut replace = false;
    let mut open = bind.state.open.image;
    // Inside a copy of a component only the picture is the copy's: how it
    // fills its box is the main's.
    let inside = bind.marks.is_inside();
    let marks = &bind.marks;
    section(
        ui,
        "Image",
        &mut open,
        |_| {},
        |ui| {
            let theme = Theme::of(ui);
            marks.mark(ui, &[OverrideProperty::Image], |ui| {
                property_row(ui, "Source", |ui| {
                    ui.label(
                        RichText::new(&shown)
                            .font(theme.body())
                            .color(theme.color.text_secondary),
                    )
                    .on_hover_text(about);
                });
            });
            if !inside {
                property_row(ui, "Fill", |ui| {
                    fitted = Dropdown::new(&mut fit_value, "Image fill", &FITS)
                        .mixed(fit.is_mixed())
                        .show(ui)
                        .changed();
                });
            }
            control_row(ui, |ui| {
                replace = ui
                    .add(
                        TextButton::new("Replace image…")
                            .kind(ButtonKind::Quiet)
                            .icon(icons::IMAGE),
                    )
                    .clicked();
            });
        },
    );
    bind.state.open.image = open;
    if fitted {
        bind.apply(
            "Change image fill",
            &set_all(&ids, "fit", value_of(&fit_value)),
        );
    }
    if replace {
        bind.out.replace_image = true;
    }
}

/// The longest source shown whole in a tooltip, in characters.
const LONGEST_SHOWN: usize = 200;

/// A short name for an image source: the file name, or "Embedded image"
/// for a `data:` URI, which is never decoded here.
fn source_name(source: &str) -> String {
    if is_data_uri(source) {
        return "Embedded image".to_owned();
    }
    match io::resolve_asset(source, None) {
        Ok(io::Asset::File(path)) => path.file_name().map_or_else(
            || shortened(source),
            |name| name.to_string_lossy().into_owned(),
        ),
        _ => shortened(source),
    }
}

/// More about an image source, for its tooltip: an embedded image's kind
/// and size, or the source as written, cut short when it is long. Only
/// the start of a `data:` URI is read.
fn source_details(source: &str) -> String {
    if !is_data_uri(source) {
        return shortened(source);
    }
    let rest = source.trim_start().get(5..).unwrap_or_default();
    let (header, data) = rest.split_once(',').unwrap_or((rest, ""));
    let media_type = header.split(';').next().unwrap_or_default().trim();
    let kind = match media_type.to_ascii_lowercase().as_str() {
        "image/png" => "PNG".to_owned(),
        "image/jpeg" | "image/jpg" => "JPEG".to_owned(),
        "image/gif" => "GIF".to_owned(),
        "image/webp" => "WebP".to_owned(),
        "" => "image".to_owned(),
        other => other.to_owned(),
    };
    let base64 = header
        .split(';')
        .any(|part| part.trim().eq_ignore_ascii_case("base64"));
    let bytes = if base64 {
        let padding = data.bytes().rev().take_while(|b| *b == b'=').count();
        (data.len() / 4 * 3).saturating_sub(padding)
    } else {
        data.len()
    };
    format!("Embedded {kind}, {}", byte_size(bytes))
}

/// A size in bytes, in the unit that reads best.
fn byte_size(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} bytes")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{:.1} MB", b / (KB * KB))
    }
}

/// `text` cut to [`LONGEST_SHOWN`] characters, with an ellipsis.
fn shortened(text: &str) -> String {
    match text.char_indices().nth(LONGEST_SHOWN) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_images_are_described_without_reading_them() {
        // Not valid base64: it is never decoded, so it does not matter.
        assert_eq!(source_name("data:image/png;base64,@@@@"), "Embedded image");
        let big = format!("data:image/png;base64,{}", "A".repeat(4 * 1024 * 1024));
        assert_eq!(source_details(&big), "Embedded PNG, 3.0 MB");
        assert_eq!(
            source_details("data:image/jpeg;base64,AAAAAA=="),
            "Embedded JPEG, 4 bytes"
        );
        assert_eq!(source_details("data:,abc"), "Embedded image, 3 bytes");
        assert_eq!(byte_size(2048), "2 KB");
        // A long file path is cut short in the tooltip.
        let long = format!("/{}/hero.png", "folder/".repeat(100));
        assert!(source_details(&long).chars().count() <= LONGEST_SHOWN + 1);
        assert_eq!(source_details("assets/hero.png"), "assets/hero.png");
    }

    #[test]
    fn sources_have_readable_names() {
        assert_eq!(source_name("assets/hero.png"), "hero.png");
        assert_eq!(source_name("data:image/png;base64,AAAA"), "Embedded image");
        assert_eq!(value_of(&TextAlign::Center), json!("center"));
        assert_eq!(
            value_of(&AutoSize::WidthAndHeight),
            json!("width_and_height")
        );
        assert_eq!(value_of(&ImageFit::Contain), json!("contain"));
    }
}
