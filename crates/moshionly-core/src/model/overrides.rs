//! Overrides: what one instance changes on the layers inside its main
//! component.
//!
//! An instance shows its main's layers as they are, except for the
//! properties it overrides. The main keeps controlling everything else, so
//! editing the main updates every instance but the properties an instance
//! has changed. An override is the new *resting* value of a property: the
//! animations of the main still play on top of it.
//!
//! Overrides are stored on the instance, by the id of the layer inside the
//! main, as a [`LayerOverride`] holding only the properties that are
//! changed. Only the properties a designer changes in a copy are
//! overridable: text and its font, fills and strokes, opacity, visibility
//! and the source of an image. Position, size and the rest belong to the
//! main.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::node::NodeData;
use super::paint::{EndStyle, Paint, Stroke, StrokeCap, StrokeJoin, StrokePosition};
use super::text::{Font, TextAlign, TextCase, VerticalAlign};
use crate::color::Color;
use crate::id::NodeId;

/// The overrides of one instance: for layers inside its main, by id, the
/// properties the instance changes.
pub type Overrides = BTreeMap<NodeId, LayerOverride>;

/// The properties one instance changes on one layer of its main. Every
/// field is optional, and a field that is left out follows the main.
///
/// ```json
/// { "content": "Buy now", "fill": "#FF5A1F", "font": { "weight": 700 } }
/// ```
///
/// A property is set on the layers that have it and ignored on the others
/// (a `content` on a rectangle, a `fill` on an image).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerOverride {
    /// Whether the layer is hidden in this copy. Replaces the layer's own
    /// `hidden`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Opacity of the layer in this copy, 0 to 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub opacity: Option<f64>,
    /// The fill in this copy, replacing the layer's as a whole. To show no
    /// fill, use a fully transparent colour such as `"#00000000"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Paint>,
    /// The parts of the stroke this copy changes. The others follow the
    /// layer's own stroke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeOverride>,
    /// The text of a text layer. Line breaks are `\n`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// The parts of the font this copy changes. The others follow the
    /// layer's own font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<FontOverride>,
    /// Font size in pixels of a text layer, more than 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub font_size: Option<f64>,
    /// Distance between baselines of a text layer as a percentage of the
    /// font size, more than 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub line_height: Option<f64>,
    /// Extra space after every letter of a text layer as a percentage of
    /// the font size; may be negative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f64>,
    /// Horizontal alignment of the lines of a text layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    /// Vertical alignment of the text of a text layer in its box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_align: Option<VerticalAlign>,
    /// Letter case applied when a text layer is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<TextCase>,
    /// Where an image layer's picture comes from: a path relative to the
    /// project file, an absolute path, or a `data:` URI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// The parts of a stroke an instance changes: each one that is given
/// replaces that part of the layer's own stroke. On a layer that has no
/// stroke, the parts left out are those of a new stroke (black, 1 pixel,
/// centred). A `width` of 0 takes the stroke away.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrokeOverride {
    /// Colour or gradient of the outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paint: Option<Paint>,
    /// Thickness in pixels, 0 or more. 0 shows no stroke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub width: Option<f64>,
    /// Whether the outline sits inside, on, or outside the edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<StrokePosition>,
    /// Shape of the ends of open paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<StrokeCap>,
    /// Shape of corners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<StrokeJoin>,
    /// What is drawn at the first anchor of every open path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_style: Option<EndStyle>,
    /// What is drawn at the last anchor of every open path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_style: Option<EndStyle>,
}

/// The parts of a font an instance changes: each one that is given
/// replaces that part of the layer's own font.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FontOverride {
    /// Family name, for example `"Inter"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    /// Weight from 1 to 1000; 400 is regular and 700 bold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 1000))]
    pub weight: Option<u16>,
    /// Whether to use the italic face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
}

/// A property of a layer that an instance can override, as a person
/// thinks of it: what a marker shows and a reset undoes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverrideProperty {
    /// The text of a text layer.
    Content,
    /// Whether the layer is hidden.
    Visibility,
    /// The layer's opacity.
    Opacity,
    /// The layer's fill.
    Fill,
    /// The layer's stroke.
    Stroke,
    /// The picture of an image layer.
    Image,
    /// The font family, weight and italic.
    Font,
    /// The font size.
    FontSize,
    /// The line height.
    LineHeight,
    /// The letter spacing.
    LetterSpacing,
    /// Horizontal and vertical alignment of the text.
    Alignment,
    /// The letter case.
    Case,
}

impl OverrideProperty {
    /// Every property, in the order the Design panel shows them.
    pub const ALL: [OverrideProperty; 12] = [
        OverrideProperty::Visibility,
        OverrideProperty::Opacity,
        OverrideProperty::Content,
        OverrideProperty::Font,
        OverrideProperty::FontSize,
        OverrideProperty::LineHeight,
        OverrideProperty::LetterSpacing,
        OverrideProperty::Alignment,
        OverrideProperty::Case,
        OverrideProperty::Image,
        OverrideProperty::Fill,
        OverrideProperty::Stroke,
    ];

    /// What the property is called to a person.
    pub fn label(self) -> &'static str {
        match self {
            OverrideProperty::Content => "text",
            OverrideProperty::Visibility => "visibility",
            OverrideProperty::Opacity => "opacity",
            OverrideProperty::Fill => "fill",
            OverrideProperty::Stroke => "stroke",
            OverrideProperty::Image => "image",
            OverrideProperty::Font => "font",
            OverrideProperty::FontSize => "font size",
            OverrideProperty::LineHeight => "line height",
            OverrideProperty::LetterSpacing => "letter spacing",
            OverrideProperty::Alignment => "alignment",
            OverrideProperty::Case => "letter case",
        }
    }
}

/// A fully transparent colour: how an override shows no fill.
const NOTHING: Color = Color::rgba(0, 0, 0, 0);

impl LayerOverride {
    /// Whether nothing is overridden.
    pub fn is_empty(&self) -> bool {
        *self == LayerOverride::default()
    }

    /// Whether `property` is overridden.
    pub fn has(&self, property: OverrideProperty) -> bool {
        match property {
            OverrideProperty::Content => self.content.is_some(),
            OverrideProperty::Visibility => self.hidden.is_some(),
            OverrideProperty::Opacity => self.opacity.is_some(),
            OverrideProperty::Fill => self.fill.is_some(),
            OverrideProperty::Stroke => self.stroke.is_some(),
            OverrideProperty::Image => self.source.is_some(),
            OverrideProperty::Font => self.font.is_some(),
            OverrideProperty::FontSize => self.font_size.is_some(),
            OverrideProperty::LineHeight => self.line_height.is_some(),
            OverrideProperty::LetterSpacing => self.letter_spacing.is_some(),
            OverrideProperty::Alignment => self.align.is_some() || self.vertical_align.is_some(),
            OverrideProperty::Case => self.case.is_some(),
        }
    }

    /// The properties that are overridden, in the order of
    /// [`OverrideProperty::ALL`].
    pub fn properties(&self) -> Vec<OverrideProperty> {
        OverrideProperty::ALL
            .into_iter()
            .filter(|property| self.has(*property))
            .collect()
    }

    /// Takes the override of `property` away: the layer follows its main
    /// again in that.
    pub fn reset(&mut self, property: OverrideProperty) {
        match property {
            OverrideProperty::Content => self.content = None,
            OverrideProperty::Visibility => self.hidden = None,
            OverrideProperty::Opacity => self.opacity = None,
            OverrideProperty::Fill => self.fill = None,
            OverrideProperty::Stroke => self.stroke = None,
            OverrideProperty::Image => self.source = None,
            OverrideProperty::Font => self.font = None,
            OverrideProperty::FontSize => self.font_size = None,
            OverrideProperty::LineHeight => self.line_height = None,
            OverrideProperty::LetterSpacing => self.letter_spacing = None,
            OverrideProperty::Alignment => {
                self.align = None;
                self.vertical_align = None;
            }
            OverrideProperty::Case => self.case = None,
        }
    }

    /// Changes the resting values in `data`, the layer of the main, to the
    /// overridden ones. Properties the layer does not have are skipped.
    pub fn apply_to(&self, data: &mut NodeData) {
        if let Some(layer) = data.layer_mut() {
            if let Some(hidden) = self.hidden {
                layer.hidden = hidden;
            }
            if let Some(opacity) = self.opacity {
                layer.opacity = opacity.clamp(0.0, 100.0);
            }
        }
        if let (Some(paint), Some(fill)) = (&self.fill, data.fill_mut()) {
            // A fill nobody can see is no fill.
            *fill = match paint {
                Paint::Solid(color) if color.a == 0 => None,
                other => Some(other.clone()),
            };
        }
        if let (Some(change), Some(stroke)) = (&self.stroke, data.stroke_mut()) {
            let mut changed = stroke.take().unwrap_or_default();
            change.apply_to(&mut changed);
            *stroke = (changed.width > 0.0).then_some(changed);
        }
        match data {
            NodeData::Text(text) => {
                if let Some(content) = &self.content {
                    text.content.clone_from(content);
                }
                if let Some(font) = &self.font {
                    font.apply_to(&mut text.font);
                }
                if let Some(size) = self.font_size {
                    text.font_size = size;
                }
                if let Some(height) = self.line_height {
                    text.line_height = height;
                }
                if let Some(spacing) = self.letter_spacing {
                    text.letter_spacing = spacing;
                }
                if let Some(align) = self.align {
                    text.align = align;
                }
                if let Some(align) = self.vertical_align {
                    text.vertical_align = align;
                }
                if let Some(case) = self.case {
                    text.case = case;
                }
            }
            NodeData::Image(image) => {
                if let Some(source) = &self.source {
                    image.source.clone_from(source);
                }
            }
            _ => {}
        }
    }

    /// The override that turns `main`, a layer of the main component, into
    /// `changed`: the overridable properties in which they differ.
    pub fn between(main: &NodeData, changed: &NodeData) -> LayerOverride {
        let mut found = LayerOverride::default();
        if let (Some(was), Some(now)) = (main.layer(), changed.layer()) {
            if was.hidden != now.hidden {
                found.hidden = Some(now.hidden);
            }
            if was.opacity != now.opacity {
                found.opacity = Some(now.opacity);
            }
        }
        if main.fill() != changed.fill() {
            found.fill = Some(changed.fill().cloned().unwrap_or(Paint::Solid(NOTHING)));
        }
        found.stroke = StrokeOverride::between(main.stroke(), changed.stroke());
        match (main, changed) {
            (NodeData::Text(was), NodeData::Text(now)) => {
                if was.content != now.content {
                    found.content = Some(now.content.clone());
                }
                found.font = FontOverride::between(&was.font, &now.font);
                if was.font_size != now.font_size {
                    found.font_size = Some(now.font_size);
                }
                if was.line_height != now.line_height {
                    found.line_height = Some(now.line_height);
                }
                if was.letter_spacing != now.letter_spacing {
                    found.letter_spacing = Some(now.letter_spacing);
                }
                if was.align != now.align {
                    found.align = Some(now.align);
                }
                if was.vertical_align != now.vertical_align {
                    found.vertical_align = Some(now.vertical_align);
                }
                if was.case != now.case {
                    found.case = Some(now.case);
                }
            }
            (NodeData::Image(was), NodeData::Image(now)) if was.source != now.source => {
                found.source = Some(now.source.clone());
            }
            _ => {}
        }
        found
    }
}

impl StrokeOverride {
    /// Changes `stroke` to what this override says.
    fn apply_to(&self, stroke: &mut Stroke) {
        if let Some(paint) = &self.paint {
            stroke.paint = paint.clone();
        }
        if let Some(width) = self.width {
            stroke.width = width.max(0.0);
        }
        if let Some(position) = self.position {
            stroke.position = position;
        }
        if let Some(cap) = self.cap {
            stroke.cap = cap;
        }
        if let Some(join) = self.join {
            stroke.join = join;
        }
        if let Some(style) = self.start_style {
            stroke.start_style = style;
        }
        if let Some(style) = self.end_style {
            stroke.end_style = style;
        }
    }

    /// The override that turns the stroke `main` into `changed`. A stroke
    /// that is taken away is a width of 0, and one added where the layer
    /// had none says its colour and width.
    fn between(main: Option<&Stroke>, changed: Option<&Stroke>) -> Option<StrokeOverride> {
        let (base, now) = match (main, changed) {
            (None, None) => return None,
            (Some(_), None) => {
                return Some(StrokeOverride {
                    width: Some(0.0),
                    ..StrokeOverride::default()
                });
            }
            (was, Some(now)) => (was.cloned().unwrap_or_default(), now),
        };
        let mut found = StrokeOverride::default();
        let added = main.is_none();
        if added || base.paint != now.paint {
            found.paint = Some(now.paint.clone());
        }
        if added || base.width != now.width {
            found.width = Some(now.width);
        }
        if base.position != now.position {
            found.position = Some(now.position);
        }
        if base.cap != now.cap {
            found.cap = Some(now.cap);
        }
        if base.join != now.join {
            found.join = Some(now.join);
        }
        if base.start_style != now.start_style {
            found.start_style = Some(now.start_style);
        }
        if base.end_style != now.end_style {
            found.end_style = Some(now.end_style);
        }
        (found != StrokeOverride::default()).then_some(found)
    }
}

impl FontOverride {
    /// Changes `font` to what this override says.
    fn apply_to(&self, font: &mut Font) {
        if let Some(family) = &self.family {
            font.family.clone_from(family);
        }
        if let Some(weight) = self.weight {
            font.weight = weight;
        }
        if let Some(italic) = self.italic {
            font.italic = italic;
        }
    }

    /// The override that turns the font `main` into `changed`.
    fn between(main: &Font, changed: &Font) -> Option<FontOverride> {
        let found = FontOverride {
            family: (main.family != changed.family).then(|| changed.family.clone()),
            weight: (main.weight != changed.weight).then_some(changed.weight),
            italic: (main.italic != changed.italic).then_some(changed.italic),
        };
        (found != FontOverride::default()).then_some(found)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::model::Node;

    fn data(value: Value) -> NodeData {
        Node::from_value(value).unwrap().data
    }

    fn label() -> NodeData {
        data(
            json!({ "id": "t", "index": "a0", "type": "text", "content": "Buy",
                     "width": 100, "height": 20, "fill": "#000000", "font_size": 12,
                     "stroke": { "paint": "#00FF00", "width": 2 } }),
        )
    }

    #[test]
    fn what_a_copy_changes_turns_the_main_layer_into_the_changed_one() {
        let main = label();
        let changed = data(
            json!({ "id": "t", "index": "a0", "type": "text", "content": "Sell",
                     "width": 100, "height": 20, "fill": "#FF0000", "font_size": 16,
                     "opacity": 40, "hidden": true, "align": "center",
                     "font": { "weight": 700 }, "case": "upper",
                     "stroke": { "paint": "#00FF00", "width": 4 } }),
        );
        let found = LayerOverride::between(&main, &changed);
        assert_eq!(
            found.properties(),
            [
                OverrideProperty::Visibility,
                OverrideProperty::Opacity,
                OverrideProperty::Content,
                OverrideProperty::Font,
                OverrideProperty::FontSize,
                OverrideProperty::Alignment,
                OverrideProperty::Case,
                OverrideProperty::Fill,
                OverrideProperty::Stroke,
            ]
        );
        let mut applied = main.clone();
        found.apply_to(&mut applied);
        assert_eq!(applied, changed);
    }

    #[test]
    fn a_layer_that_has_not_changed_overrides_nothing() {
        let found = LayerOverride::between(&label(), &label());
        assert!(found.is_empty());
        assert!(found.properties().is_empty());
        let mut applied = label();
        found.apply_to(&mut applied);
        assert_eq!(applied, label());
    }

    #[test]
    fn a_stroke_override_keeps_what_it_does_not_name() {
        let found = LayerOverride {
            stroke: Some(StrokeOverride {
                width: Some(6.0),
                ..StrokeOverride::default()
            }),
            ..LayerOverride::default()
        };
        let mut applied = label();
        found.apply_to(&mut applied);
        let stroke = applied.stroke().unwrap();
        assert_eq!(stroke.width, 6.0);
        assert_eq!(stroke.paint, Paint::from(Color::rgb(0, 255, 0)));
    }

    #[test]
    fn a_stroke_with_no_width_and_a_see_through_fill_mean_none() {
        let found = LayerOverride {
            fill: Some(Paint::Solid(NOTHING)),
            stroke: Some(StrokeOverride {
                width: Some(0.0),
                ..StrokeOverride::default()
            }),
            ..LayerOverride::default()
        };
        let mut applied = label();
        found.apply_to(&mut applied);
        assert!(applied.fill().is_none());
        assert!(applied.stroke().is_none());
        // And taking the fill and stroke away from the main is that override.
        let mut bare = label();
        *bare.fill_mut().unwrap() = None;
        *bare.stroke_mut().unwrap() = None;
        assert_eq!(LayerOverride::between(&label(), &bare), found);
    }

    #[test]
    fn properties_a_layer_does_not_have_are_skipped() {
        let found = LayerOverride {
            content: Some("Hi".to_owned()),
            font_size: Some(30.0),
            source: Some("x.png".to_owned()),
            ..LayerOverride::default()
        };
        let mut rect = data(
            json!({ "id": "r", "index": "a0", "type": "rect", "width": 10,
                                    "height": 10 }),
        );
        let before = rect.clone();
        found.apply_to(&mut rect);
        assert_eq!(rect, before);
    }

    #[test]
    fn an_opacity_out_of_range_is_held_to_the_range_when_drawn() {
        let found = LayerOverride {
            opacity: Some(250.0),
            ..LayerOverride::default()
        };
        let mut applied = label();
        found.apply_to(&mut applied);
        assert_eq!(applied.layer().unwrap().opacity, 100.0);
    }

    #[test]
    fn resetting_a_property_forgets_only_that_property() {
        let mut found = LayerOverride {
            content: Some("Hi".to_owned()),
            align: Some(TextAlign::Center),
            vertical_align: Some(VerticalAlign::Middle),
            hidden: Some(true),
            ..LayerOverride::default()
        };
        found.reset(OverrideProperty::Alignment);
        assert_eq!(
            found.properties(),
            [OverrideProperty::Visibility, OverrideProperty::Content]
        );
        found.reset(OverrideProperty::Content);
        found.reset(OverrideProperty::Visibility);
        assert!(found.is_empty());
    }

    #[test]
    fn an_override_is_written_with_only_what_it_changes_and_refuses_unknown_names() {
        let found = LayerOverride {
            content: Some("Hi".to_owned()),
            font: Some(FontOverride {
                weight: Some(700),
                ..FontOverride::default()
            }),
            ..LayerOverride::default()
        };
        let value = serde_json::to_value(&found).unwrap();
        assert_eq!(value, json!({ "content": "Hi", "font": { "weight": 700 } }));
        assert_eq!(
            serde_json::from_value::<LayerOverride>(value).unwrap(),
            found
        );
        assert!(serde_json::from_value::<LayerOverride>(json!({ "colour": "#FF0000" })).is_err());
        assert!(serde_json::from_value::<LayerOverride>(json!({ "font": { "size": 3 } })).is_err());
    }

    #[test]
    fn every_property_has_a_name_and_a_place_in_the_order() {
        let labels: std::collections::HashSet<_> = OverrideProperty::ALL
            .iter()
            .map(|property| property.label())
            .collect();
        assert_eq!(labels.len(), OverrideProperty::ALL.len());
    }
}
