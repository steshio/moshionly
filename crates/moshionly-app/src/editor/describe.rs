//! Words for nodes: the names the layer list and the timeline show.

use moshionly_core::model::{AnimationKind, NodeData};
use moshionly_core::{Document, Node, NodeType};

/// The name of a node type in the interface: "Rectangle", "Fade in".
pub fn type_label(ty: NodeType) -> &'static str {
    use NodeType as T;
    match ty {
        T::Artboard => "Scene",
        T::Frame => "Frame",
        T::Group => "Group",
        T::MaskGroup => "Mask group",
        T::Rect => "Rectangle",
        T::Ellipse => "Ellipse",
        T::Star => "Star",
        T::Path => "Path",
        T::Text => "Text",
        T::Image => "Image",
        T::Component => "Component",
        T::Instance => "Instance",
        T::Video => "Video",
        T::Move => "Move",
        T::Rotate => "Rotate",
        T::Scale => "Scale",
        T::Opacity => "Opacity",
        T::Resize => "Resize",
        T::Fill => "Fill",
        T::Stroke => "Stroke",
        T::CornerRadius => "Corner radius",
        T::Blur => "Blur",
        T::Shadow => "Shadow",
        T::Glow => "Glow",
        T::Noise => "Noise",
        T::DirectionalBlur => "Directional blur",
        T::Show => "Show",
        T::Hide => "Hide",
        T::FadeIn => "Fade in",
        T::FadeOut => "Fade out",
        T::SlideIn => "Slide in",
        T::SlideOut => "Slide out",
        T::GrowIn => "Grow in",
        T::GrowOut => "Grow out",
        T::ShrinkIn => "Shrink in",
        T::ShrinkOut => "Shrink out",
        T::SpinIn => "Spin in",
        T::SpinOut => "Spin out",
        T::BlurIn => "Blur in",
        T::BlurOut => "Blur out",
        T::RevealIn => "Reveal in",
        T::RevealOut => "Reveal out",
        T::TextIn => "Text in",
        T::TextOut => "Text out",
        T::Counter => "Counter",
        T::Audio => "Sound",
        T::AnimationGroup => "Folder",
    }
}

/// The longest name made from a text layer's content.
const TEXT_NAME_LENGTH: usize = 40;

/// The name shown for a node: its own name, or for an unnamed text layer
/// the start of its text, or else its type.
pub fn display_name(node: &Node) -> String {
    let name = node.name().trim();
    if !name.is_empty() {
        return name.to_owned();
    }
    if let NodeData::Text(text) = &node.data {
        let line = text.content.lines().next().unwrap_or("").trim();
        if !line.is_empty() {
            let mut short: String = line.chars().take(TEXT_NAME_LENGTH).collect();
            if line.chars().count() > TEXT_NAME_LENGTH {
                short.push('…');
            }
            return short;
        }
    }
    type_label(node.node_type()).to_owned()
}

/// `message` with the layers it names by id named the way the layer list
/// names them instead, in quotes: “Card”.
///
/// The engine's messages are worded for agents, which need ids: a layer is
/// `rect "x7Gq2Lp0aB1c" (Card)`, or `layer "x7Gq2Lp0aB1c"`. People read
/// names. Layers of `document` are named as the list shows them; a layer
/// that is not in it, such as one of a design still being added, by the
/// name in the message.
pub fn readable(document: &Document, message: &str) -> String {
    if !message.contains('"') {
        return message.to_owned();
    }
    let mut text = message.to_owned();
    for node in document.nodes() {
        let id = format!("\"{}\"", node.id);
        if !text.contains(&id) {
            continue;
        }
        let name = format!("“{}”", display_name(node));
        text = text.replace(&node.label(), &name);
        text = text.replace(&id, &name);
    }
    named_labels(&text)
}

/// `text` with every label of the form `rect "x7Gq2Lp0aB1c" (Card)` written
/// as “Card”. Labels without a name are left alone: a quoted word after a
/// type can be something else, such as `image "photo"`.
fn named_labels(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'scan: while let Some(c) = rest.chars().next() {
        let at_word_start = out
            .chars()
            .next_back()
            .is_none_or(|before| !before.is_alphanumeric() && before != '_');
        if at_word_start {
            for ty in NodeType::ALL {
                if let Some((name, length)) = named_label_at(rest, ty.as_str()) {
                    out.push('“');
                    out.push_str(name);
                    out.push('”');
                    rest = &rest[length..];
                    continue 'scan;
                }
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The name in a label of type `ty` at the start of `text`, such as
/// `rect "x7Gq2Lp0aB1c" (Card)`, and the label's length in bytes.
fn named_label_at<'a>(text: &'a str, ty: &str) -> Option<(&'a str, usize)> {
    let after_type = text.strip_prefix(ty)?.strip_prefix(" \"")?;
    let id_length = after_type.find('"')?;
    let id = &after_type[..id_length];
    let id_like = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if id.is_empty() || !id.chars().all(id_like) {
        return None;
    }
    let after_id = after_type[id_length + 1..].strip_prefix(" (")?;
    // The name may hold brackets of its own, as in "Icon (24px)": the
    // label ends at the bracket that closes the one before the name.
    let mut depth = 1;
    let name_length = after_id.char_indices().find_map(|(at, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(at)
    })?;
    let name = after_id[..name_length].trim();
    if name.is_empty() {
        return None;
    }
    let length = text.len() - after_id.len() + name_length + 1;
    Some((name, length))
}

/// The family of an animation for the timeline's colours: what it does to
/// the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionFamily {
    /// Brings a layer in.
    Entrance,
    /// Takes a layer away.
    Exit,
    /// Changes a property.
    Change,
    /// Animates text.
    Text,
    /// Happens at one moment.
    Instant,
}

/// Which family an animation type belongs to; `None` for layers, folders
/// and sound.
pub fn action_family(ty: NodeType) -> Option<ActionFamily> {
    let kind = ty.animation_kind()?;
    Some(match kind {
        AnimationKind::Instant => ActionFamily::Instant,
        AnimationKind::Text => ActionFamily::Text,
        // Sound and folders change no layer.
        AnimationKind::Media | AnimationKind::Structure => return None,
        _ if ty.is_entrance() => ActionFamily::Entrance,
        _ if ty.is_exit() => ActionFamily::Exit,
        _ => ActionFamily::Change,
    })
}

/// The next free name of the form `"<base> <n>"`: one more than the highest
/// number already used with that base.
pub fn next_name<'a>(base: &str, existing: impl IntoIterator<Item = &'a str>) -> String {
    let highest = existing
        .into_iter()
        .filter_map(|name| {
            name.strip_prefix(base)?
                .strip_prefix(' ')?
                .parse::<u32>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    format!("{base} {}", highest + 1)
}

#[cfg(test)]
mod tests {
    use moshionly_core::model::{LayerProps, RectLayer, TextLayer};

    use super::*;

    #[test]
    fn unnamed_layers_are_named_by_their_type_or_text() {
        let rect = Node::new(RectLayer::default());
        assert_eq!(display_name(&rect), "Rectangle");
        let named = Node::new(RectLayer {
            layer: LayerProps::new("  Card ", 0.0, 0.0, 1.0, 1.0),
            ..RectLayer::default()
        });
        assert_eq!(display_name(&named), "Card");
        let text = Node::new(TextLayer {
            content: "Hello there\nsecond line".to_owned(),
            ..TextLayer::default()
        });
        assert_eq!(display_name(&text), "Hello there");
        let long = Node::new(TextLayer {
            content: "x".repeat(60),
            ..TextLayer::default()
        });
        assert_eq!(display_name(&long).chars().count(), TEXT_NAME_LENGTH + 1);
        let empty = Node::new(TextLayer::default());
        assert_eq!(display_name(&empty), "Text");
    }

    #[test]
    fn messages_name_layers_as_the_list_does() {
        let mut document = Document::new("Test");
        let (artboard, edits) =
            moshionly_core::build::add_artboard(&document, "Scene 1", 100.0, 100.0).unwrap();
        document.apply(&edits).unwrap();
        let card = moshionly_core::build::default_layer(NodeType::Rect).unwrap();
        let (card, edits) = moshionly_core::build::add_layer(&document, &artboard, card).unwrap();
        document.apply(&edits).unwrap();
        let label = document.get(&card).unwrap().label();
        let name = display_name(document.get(&card).unwrap());
        assert!(label.contains(&card.to_string()), "{label}");

        let said = readable(&document, &format!("{label} is not a component"));
        assert_eq!(said, format!("“{name}” is not a component"));
        let said = readable(
            &document,
            &format!("the font \"Inter\" of layer \"{card}\" is missing"),
        );
        assert_eq!(
            said,
            format!("the font \"Inter\" of layer “{name}” is missing")
        );
        // Messages without ids are left as they are.
        assert_eq!(readable(&document, "Saved."), "Saved.");
        assert_eq!(
            readable(&document, "Could not open \"teaser.moshi\""),
            "Could not open \"teaser.moshi\""
        );
    }

    #[test]
    fn layers_from_elsewhere_are_named_by_their_label() {
        let document = Document::new("Test");
        assert_eq!(
            readable(
                &document,
                "video \"w7ZoaQV0cP3Q\" (Beach clip) cannot come from Figma"
            ),
            "“Beach clip” cannot come from Figma"
        );
        assert_eq!(
            readable(
                &document,
                "an instance of component \"a_1\" (Card) cannot go in group \"b-2\" (Row)"
            ),
            "an instance of “Card” cannot go in “Row”"
        );
        // A quoted word after a type is not always a layer.
        let source = "the image \"photo.png\" of layer \"x\" could not be loaded";
        assert_eq!(readable(&document, source), source);
        // Only whole words are types.
        assert_eq!(
            readable(&document, "subtext \"a\" (b)"),
            "subtext \"a\" (b)"
        );
        // A name with brackets of its own is kept whole.
        assert_eq!(
            readable(&document, "rect \"abc\" (Icon (24px)) is not a layer"),
            "“Icon (24px)” is not a layer"
        );
    }

    #[test]
    fn animations_fall_into_families() {
        assert_eq!(
            action_family(NodeType::FadeIn),
            Some(ActionFamily::Entrance)
        );
        assert_eq!(action_family(NodeType::SlideOut), Some(ActionFamily::Exit));
        assert_eq!(action_family(NodeType::Move), Some(ActionFamily::Change));
        assert_eq!(action_family(NodeType::TextIn), Some(ActionFamily::Text));
        assert_eq!(action_family(NodeType::Show), Some(ActionFamily::Instant));
        assert_eq!(action_family(NodeType::AnimationGroup), None);
        assert_eq!(action_family(NodeType::Rect), None);
    }

    #[test]
    fn new_names_count_up() {
        assert_eq!(next_name("Rectangle", []), "Rectangle 1");
        assert_eq!(
            next_name(
                "Rectangle",
                ["Rectangle 1", "Rectangle 7", "Rectangle x", "Ellipse 9"]
            ),
            "Rectangle 8"
        );
        assert_eq!(next_name("Scene", ["Scene", "Scene 2"]), "Scene 3");
    }

    #[test]
    fn every_type_has_a_label() {
        for ty in NodeType::ALL {
            assert!(!type_label(*ty).is_empty());
        }
    }
}
