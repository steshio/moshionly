//! The fonts a project's text uses, which of them this computer lacks, and
//! putting one in the place of another across the whole project.
//!
//! Everything here works on a document and plain names. What is installed
//! is asked of the caller, so the rules can be tested without any font.

use std::collections::BTreeMap;

use moshionly_core::model::NodeData;
use moshionly_core::{Document, Edit};
use serde_json::json;

/// A family in one weight, and how many text layers are set in it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FontUse {
    /// The family, as the layers spell it.
    pub family: String,
    /// The weight, from 1 to 1000.
    pub weight: u16,
    /// How many text layers use this family in this weight.
    pub layers: usize,
}

/// The families and weights the text layers of `document` use, by family
/// and then weight.
pub fn fonts_used(document: &Document) -> Vec<FontUse> {
    let mut counts: BTreeMap<(String, u16), usize> = BTreeMap::new();
    for node in document.nodes_unordered() {
        if let NodeData::Text(text) = &node.data {
            *counts
                .entry((text.font.family.clone(), text.font.weight))
                .or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|((family, weight), layers)| FontUse {
            family,
            weight,
            layers,
        })
        .collect()
}

/// The distinct families of `uses`, in alphabetical order. Names that
/// differ only in case are one family, spelled as first met.
pub fn families_used(uses: &[FontUse]) -> Vec<String> {
    let mut families: Vec<String> = Vec::new();
    for used in uses {
        if !families
            .iter()
            .any(|known| known.eq_ignore_ascii_case(&used.family))
        {
            families.push(used.family.clone());
        }
    }
    families.sort_by_key(|family| family.to_lowercase());
    families
}

/// The fonts of `uses` whose family `has` says is not there. A layer with
/// no family name is drawn in the default family, which is always there.
pub fn missing(uses: &[FontUse], has: impl Fn(&str) -> bool) -> Vec<FontUse> {
    uses.iter()
        .filter(|used| !used.family.trim().is_empty() && !has(&used.family))
        .cloned()
        .collect()
}

/// How many distinct families `uses` holds, ignoring case.
pub fn family_count(uses: &[FontUse]) -> usize {
    families_used(uses).len()
}

/// One font to put in the place of another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    /// The family to replace, as the layers spell it (case is ignored).
    pub family: String,
    /// The weight to replace: only layers in this weight change.
    pub weight: u16,
    /// The family that goes in its place.
    pub with_family: String,
    /// The weight that goes in its place.
    pub with_weight: u16,
}

/// The edits that carry out `replacements` on every text layer of
/// `document`, in the order the layers are written in the file. A layer
/// takes the first replacement that matches its family and weight. Its
/// italic setting stays.
pub fn replace_fonts(document: &Document, replacements: &[Replacement]) -> Vec<Edit> {
    document
        .nodes()
        .filter_map(|node| {
            let NodeData::Text(text) = &node.data else {
                return None;
            };
            let found = replacements.iter().find(|replacement| {
                replacement.weight == text.font.weight
                    && replacement.family.eq_ignore_ascii_case(&text.font.family)
            })?;
            let same =
                found.with_family == text.font.family && found.with_weight == text.font.weight;
            (!same).then(|| {
                Edit::set(
                    node.id.clone(),
                    "font",
                    json!({ "family": found.with_family, "weight": found.with_weight }),
                )
            })
        })
        .collect()
}

/// The weight among `weights` nearest to `wanted`; the lighter one when two
/// are as near. `wanted` itself when there are none to choose from.
pub fn nearest_weight(weights: &[u16], wanted: u16) -> u16 {
    weights
        .iter()
        .copied()
        .min_by_key(|weight| (weight.abs_diff(wanted), *weight))
        .unwrap_or(wanted)
}

/// Names of the common weights, for weight menus.
pub fn weight_name(weight: u16) -> String {
    let name = match weight {
        100 => "Thin",
        200 => "Extra light",
        300 => "Light",
        400 => "Regular",
        500 => "Medium",
        600 => "Semibold",
        700 => "Bold",
        800 => "Extra bold",
        900 => "Black",
        _ => return weight.to_string(),
    };
    format!("{name} · {weight}")
}

/// Puts `family` first in `recent`, once, and keeps at most `limit`.
/// Returns whether the list changed.
pub fn remember(recent: &mut Vec<String>, family: &str, limit: usize) -> bool {
    if family.trim().is_empty() || recent.first().is_some_and(|first| first == family) {
        return false;
    }
    recent.retain(|known| !known.eq_ignore_ascii_case(family));
    recent.insert(0, family.to_owned());
    recent.truncate(limit);
    true
}

#[cfg(test)]
mod tests {
    use moshionly_core::io;

    use super::*;

    /// Text layers in Inter regular, Inter bold, Playfair Display bold (two
    /// of them, one italic), "playfair display" regular, and Zapfino.
    fn document() -> Document {
        io::parse(
            r##"{"format":"moshionly","version":1,"name":"Fonts","nodes":[
            {"id":"board","parent":null,"index":"a0","type":"artboard","name":"Board",
             "width":400,"height":400,"fill":"#FFFFFF"},
            {"id":"a","parent":"board","index":"a0","type":"text","name":"A","content":"A"},
            {"id":"b","parent":"board","index":"a1","type":"text","name":"B","content":"B",
             "font":{"weight":700}},
            {"id":"c","parent":"board","index":"a2","type":"text","name":"C","content":"C",
             "font":{"family":"Playfair Display","weight":700}},
            {"id":"d","parent":"board","index":"a3","type":"text","name":"D","content":"D",
             "font":{"family":"Playfair Display","weight":700,"italic":true}},
            {"id":"e","parent":"board","index":"a4","type":"text","name":"E","content":"E",
             "font":{"family":"playfair display"}},
            {"id":"f","parent":"board","index":"a5","type":"text","name":"F","content":"F",
             "font":{"family":"Zapfino"}},
            {"id":"shape","parent":"board","index":"a6","type":"rect","name":"Box",
             "width":10,"height":10}
        ]}"##,
        )
        .unwrap()
    }

    fn used(family: &str, weight: u16, layers: usize) -> FontUse {
        FontUse {
            family: family.to_owned(),
            weight,
            layers,
        }
    }

    #[test]
    fn the_fonts_a_project_uses_are_counted_by_family_and_weight() {
        assert_eq!(
            fonts_used(&document()),
            [
                used("Inter", 400, 1),
                used("Inter", 700, 1),
                used("Playfair Display", 700, 2),
                used("Zapfino", 400, 1),
                used("playfair display", 400, 1),
            ]
        );
        assert_eq!(
            families_used(&fonts_used(&document())),
            ["Inter", "Playfair Display", "Zapfino"],
            "families in alphabetical order, case ignored"
        );
        assert_eq!(family_count(&fonts_used(&document())), 3);
        assert_eq!(fonts_used(&Document::new("Empty")), []);
    }

    #[test]
    fn missing_fonts_are_the_ones_the_machine_lacks() {
        let uses = fonts_used(&document());
        // A machine with Inter and Zapfino: Playfair Display is missing in
        // both spellings, and each weight is listed.
        let has = |family: &str| matches!(family.to_lowercase().as_str(), "inter" | "zapfino");
        assert_eq!(
            missing(&uses, has),
            [
                used("Playfair Display", 700, 2),
                used("playfair display", 400, 1)
            ]
        );
        assert_eq!(missing(&uses, |_| true), []);
        // A blank family is drawn in the default family: never missing.
        let blank = [used("  ", 400, 1)];
        assert_eq!(missing(&blank, |_| false), []);
    }

    fn swap(family: &str, weight: u16, with_family: &str, with_weight: u16) -> Replacement {
        Replacement {
            family: family.to_owned(),
            weight,
            with_family: with_family.to_owned(),
            with_weight,
        }
    }

    #[test]
    fn replacing_fonts_lists_one_edit_for_each_layer_that_uses_one() {
        let edits = replace_fonts(
            &document(),
            &[
                swap("Playfair Display", 700, "Lora", 600),
                swap("Playfair Display", 400, "Lora", 400),
                swap("Zapfino", 400, "Inter", 400),
            ],
        );
        let ids: Vec<String> = edits
            .iter()
            .map(|edit| edit.node_id().to_string())
            .collect();
        // In file order; "e" is spelled in lower case and matched all the same.
        assert_eq!(ids, ["c", "d", "e", "f"]);
        assert_eq!(
            serde_json::to_value(&edits[0]).unwrap()["patch"]["font"],
            json!({ "family": "Lora", "weight": 600 })
        );

        // Applied, the family and weight change and the italic stays.
        let mut changed = document();
        changed.apply(&edits).unwrap();
        let font = |id: &str| match &changed.get(&id.into()).unwrap().data {
            NodeData::Text(text) => text.font.clone(),
            _ => unreachable!(),
        };
        assert_eq!((font("c").family.as_str(), font("c").weight), ("Lora", 600));
        assert!(font("d").italic, "italic is kept");
        assert_eq!((font("e").family.as_str(), font("e").weight), ("Lora", 400));
        assert_eq!(font("f").family, "Inter");
        // Layers that were not replaced are as they were.
        assert_eq!(
            (font("a").family.as_str(), font("b").weight),
            ("Inter", 700)
        );
        assert_eq!(
            missing(&fonts_used(&changed), |f| f != "Playfair Display"),
            []
        );
    }

    #[test]
    fn replacing_a_font_with_itself_or_a_font_nobody_uses_changes_nothing() {
        let doc = document();
        assert_eq!(replace_fonts(&doc, &[]), []);
        assert_eq!(
            replace_fonts(&doc, &[swap("Zapfino", 400, "Zapfino", 400)]),
            []
        );
        assert_eq!(
            replace_fonts(&doc, &[swap("Zapfino", 900, "Inter", 400)]),
            []
        );
        // The first match wins when a font is listed twice.
        let edits = replace_fonts(
            &doc,
            &[
                swap("Zapfino", 400, "Lora", 400),
                swap("Zapfino", 400, "Inter", 400),
            ],
        );
        assert_eq!(
            serde_json::to_value(&edits[0]).unwrap()["patch"]["font"]["family"],
            "Lora"
        );
    }

    #[test]
    fn the_nearest_weight_is_chosen_from_what_a_family_has() {
        assert_eq!(nearest_weight(&[400, 700], 600), 700);
        assert_eq!(nearest_weight(&[400, 700], 500), 400);
        assert_eq!(
            nearest_weight(&[400, 600], 500),
            400,
            "the lighter on a tie"
        );
        assert_eq!(nearest_weight(&[300, 900], 400), 300);
        assert_eq!(nearest_weight(&[], 600), 600);
    }

    #[test]
    fn weights_have_readable_names() {
        assert_eq!(weight_name(700), "Bold · 700");
        assert_eq!(weight_name(450), "450");
    }

    #[test]
    fn recent_fonts_keep_the_newest_first_once_each() {
        let mut recent = Vec::new();
        assert!(remember(&mut recent, "Inter", 3));
        assert!(remember(&mut recent, "Lora", 3));
        assert!(remember(&mut recent, "Merriweather", 3));
        assert!(!remember(&mut recent, "Merriweather", 3), "already first");
        assert!(remember(&mut recent, "inter", 3), "moved up, once");
        assert_eq!(recent, ["inter", "Merriweather", "Lora"]);
        assert!(remember(&mut recent, "Oswald", 3));
        assert_eq!(recent, ["Oswald", "inter", "Merriweather"], "at most three");
        assert!(!remember(&mut recent, "  ", 3), "no blank names");
    }
}
