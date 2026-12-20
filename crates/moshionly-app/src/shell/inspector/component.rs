//! The Component section of the Design tab: which main an instance shows
//! and how much later it plays the main's animations, and how many
//! instances a main has.

use egui::{Label, RichText, Ui};
use moshionly_core::model::NodeData;
use moshionly_core::{Document, NodeId, NodeType};

use super::{Bind, numeric};
use crate::{
    commands::CommandId,
    editor::{
        components::shown_main,
        describe::display_name,
        inspect::{Inspected, set_all, tidy},
    },
    theme::{Theme, Tone, icons},
    widgets::{ButtonKind, IconButton, TextButton, control_row, property_row, section},
};

/// The furthest an instance's time offset goes either way: an hour, in
/// milliseconds.
const MAX_OFFSET: f64 = 3_600_000.0;

/// The most layers listed under a copy as changed in it.
const MAX_LISTED: usize = 12;

/// The longest name of a layer shown in the list of what a copy changes,
/// in characters.
const LONGEST_NAME: usize = 22;

/// `name` cut to fit a button, with an ellipsis when it is cut.
fn shortened(name: &str) -> String {
    let name = name.trim();
    if name.chars().count() <= LONGEST_NAME {
        return name.to_owned();
    }
    let kept: String = name.chars().take(LONGEST_NAME - 1).collect();
    format!("{}…", kept.trim_end())
}

/// The Component section, when every selected layer is an instance or
/// every selected layer is a main component.
pub(super) fn component_section(ui: &mut Ui, bind: &mut Bind<'_>, inspected: &Inspected<'_>) {
    if inspected.all_of(NodeType::Instance) {
        instance_section(ui, bind, inspected);
    } else if inspected.all_of(NodeType::Component) {
        main_section(ui, bind, inspected);
    }
}

/// The time offset of an instance.
fn time_offset(data: &NodeData) -> Option<f64> {
    match data {
        NodeData::Instance(instance) => Some(instance.time_offset),
        _ => None,
    }
}

/// What the Main row says: the name of the main the instances show.
fn main_label(document: &Document, mains: &[&NodeId]) -> String {
    match mains {
        [one] => document
            .get(one)
            .map_or_else(|| "Missing".to_owned(), display_name),
        _ => "Several components".to_owned(),
    }
}

/// "Main component · 3 instances".
pub(super) fn main_summary(instances: usize) -> String {
    match instances {
        1 => "Main component · 1 instance".to_owned(),
        count => format!("Main component · {count} instances"),
    }
}

/// "1 property is", "3 properties are": how much a copy changes.
fn changed_count(count: usize) -> String {
    match count {
        1 => "1 property is".to_owned(),
        count => format!("{count} properties are"),
    }
}

/// A line of quiet, wrapping text under the controls.
pub(super) fn note(ui: &mut Ui, text: &str) {
    let theme = Theme::of(ui);
    ui.add_space(theme.space.xs);
    ui.add(
        Label::new(
            RichText::new(text)
                .font(theme.small())
                .color(theme.color.text_tertiary),
        )
        .wrap(),
    );
    ui.add_space(theme.space.sm);
}

/// The main the selected instances show, their time offset, and the
/// buttons to go to the main or detach them.
fn instance_section(ui: &mut Ui, bind: &mut Bind<'_>, inspected: &Inspected<'_>) {
    let document = std::sync::Arc::clone(bind.editor.document());
    let ids = inspected.ids();
    let Some(offset) = inspected.number(|node| time_offset(&node.data)) else {
        return;
    };
    let mut mains: Vec<&NodeId> = inspected
        .nodes()
        .iter()
        .filter_map(|node| node.component())
        .collect();
    mains.sort();
    mains.dedup();
    let main = main_label(&document, &mains);
    // The same rule as the Go to main component command's.
    let can_go = shown_main(&document, &ids).is_some();
    // What the copies change in the layers of their main, and for one copy
    // the layers it changes: a layer the copy hides cannot be clicked on
    // the canvas, so this is the way back to it.
    let changes = bind.editor.changes_in_selection();
    let changed_layers = match ids.as_slice() {
        [copy] => bind.editor.changed_layers(copy),
        _ => Vec::new(),
    };
    let mut open = bind.state.open.component;
    let mut changed = None;
    let (mut go, mut detach, mut reset) = (false, false, false);
    let (mut select, mut reset_layer) = (None, None);
    section(
        ui,
        "Component",
        &mut open,
        |_| {},
        |ui| {
            let theme = Theme::of(ui);
            let violet = theme.color.tone(Tone::Violet).text;
            property_row(ui, "Main", |ui| {
                ui.label(RichText::new(&main).font(theme.body_medium()).color(violet));
            });
            property_row(ui, "Time offset", |ui| {
                changed = Some(numeric(ui, &offset, "Time offset", |field| {
                    field
                        .icon(icons::TIMER)
                        .unit("ms")
                        .conversions(crate::widgets::numeric::MILLISECONDS)
                        .range(-MAX_OFFSET..=MAX_OFFSET)
                        .step(10.0)
                        .decimals(0)
                }));
            });
            note(
                ui,
                "The copy plays the main's animations this much later. \
                 Give each copy a little more to stagger them.",
            );
            control_row(ui, |ui| {
                go = ui
                    .add_enabled(
                        can_go,
                        TextButton::new("Go to main")
                            .kind(ButtonKind::Quiet)
                            .icon(icons::ARROW_SQUARE_OUT),
                    )
                    .clicked();
                detach = ui
                    .add(
                        TextButton::new("Detach")
                            .kind(ButtonKind::Quiet)
                            .icon(icons::LINK_SIMPLE_BREAK)
                            .tooltip("Turn into a plain group that looks the same"),
                    )
                    .clicked();
            });
            // Only a copy that changes something has something to reset.
            if changes > 0 {
                note(
                    ui,
                    &format!(
                        "{} changed from the main component. Double-click the copy \
                         to see which{}",
                        changed_count(changes),
                        if changed_layers.is_empty() {
                            "."
                        } else {
                            ", or pick a layer here."
                        }
                    ),
                );
                for layer in changed_layers.iter().take(MAX_LISTED) {
                    control_row(ui, |ui| {
                        let name = shortened(&layer.name);
                        let what = layer
                            .properties
                            .iter()
                            .map(|property| property.label())
                            .collect::<Vec<_>>()
                            .join(", ");
                        let tooltip = format!("Changed here: {what}. Select it in this copy");
                        if ui
                            .add(
                                TextButton::new(&name)
                                    .kind(ButtonKind::Quiet)
                                    .tooltip(&tooltip),
                            )
                            .clicked()
                        {
                            select = Some(layer.id.clone());
                        }
                        let reset_name = format!("Reset changes to {name}");
                        if ui
                            .add(
                                IconButton::new(icons::ARROW_COUNTER_CLOCKWISE)
                                    .dimmed(true)
                                    .tooltip(&reset_name),
                            )
                            .clicked()
                        {
                            reset_layer = Some(layer.id.clone());
                        }
                    });
                }
                if changed_layers.len() > MAX_LISTED {
                    note(
                        ui,
                        &format!("and {} more layers.", changed_layers.len() - MAX_LISTED),
                    );
                }
                control_row(ui, |ui| {
                    reset = ui
                        .add(
                            TextButton::new("Reset all changes")
                                .kind(ButtonKind::Quiet)
                                .icon(icons::ARROW_COUNTER_CLOCKWISE)
                                .tooltip("Make this copy follow the main component again"),
                        )
                        .clicked();
                });
            }
        },
    );
    bind.state.open.component = open;
    if reset {
        bind.out.commands.push(CommandId::ResetChanges);
    }
    if let [copy] = ids.as_slice() {
        if let Some(layer) = select {
            bind.editor.select_in_copy(copy, &layer);
        }
        if let Some(layer) = reset_layer
            && let Err(message) = bind.editor.reset_layer_of(copy, &layer)
        {
            bind.out.error = Some(message);
        }
    }
    if let Some((response, value)) = changed {
        bind.field(&response, "Change time offset", || {
            set_all(&ids, "time_offset", tidy(value))
        });
    }
    if go {
        bind.out.commands.push(CommandId::GoToMainComponent);
    }
    if detach {
        bind.out.commands.push(CommandId::DetachInstance);
    }
}

/// How many instances the selected mains have, and a button to place one
/// more.
fn main_section(ui: &mut Ui, bind: &mut Bind<'_>, inspected: &Inspected<'_>) {
    let document = std::sync::Arc::clone(bind.editor.document());
    let instances: usize = inspected
        .nodes()
        .iter()
        .map(|node| document.instances_of(&node.id).len())
        .sum();
    let summary = main_summary(instances);
    let mut open = bind.state.open.component;
    let mut insert = false;
    section(
        ui,
        "Component",
        &mut open,
        |_| {},
        |ui| {
            let theme = Theme::of(ui);
            let violet = theme.color.tone(Tone::Violet).text;
            control_row(ui, |ui| {
                ui.label(
                    RichText::new(&summary)
                        .font(theme.body_medium())
                        .color(violet),
                );
            });
            note(
                ui,
                "Every instance shows this component and its animations: \
                 change it here and they all change.",
            );
            control_row(ui, |ui| {
                insert = ui
                    .add(
                        TextButton::new("Insert instance")
                            .kind(ButtonKind::Quiet)
                            .icon(icons::DIAMOND),
                    )
                    .clicked();
            });
        },
    );
    bind.state.open.component = open;
    if insert {
        bind.out.commands.push(CommandId::InsertInstance);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_main_says_how_many_instances_it_has() {
        assert_eq!(main_summary(0), "Main component · 0 instances");
        assert_eq!(main_summary(1), "Main component · 1 instance");
        assert_eq!(main_summary(3), "Main component · 3 instances");
    }

    #[test]
    fn a_long_layer_name_is_cut_to_fit_a_button() {
        assert_eq!(shortened("  Buy now "), "Buy now");
        let exact = "x".repeat(LONGEST_NAME);
        assert_eq!(shortened(&exact), exact, "just fits");
        let cut = shortened("abcdefghijklmnopqrstuvwxyz");
        assert_eq!(cut, "abcdefghijklmnopqrstu…");
        assert_eq!(cut.chars().count(), LONGEST_NAME);
        // No space is left hanging in front of the ellipsis.
        assert_eq!(
            shortened("A very long name for a layer"),
            "A very long name for…"
        );
    }

    #[test]
    fn a_copy_says_how_much_it_changes() {
        assert_eq!(changed_count(1), "1 property is");
        assert_eq!(changed_count(3), "3 properties are");
    }

    #[test]
    fn the_main_row_names_one_main() {
        let document = moshionly_core::io::parse(
            r##"{"format":"moshionly","version":2,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard"},
            {"id":"card","parent":"ab","index":"a0","type":"component","name":"Card"}
            ]}"##,
        )
        .unwrap();
        let card = NodeId::from("card");
        let gone = NodeId::from("gone");
        assert_eq!(main_label(&document, &[&card]), "Card");
        assert_eq!(main_label(&document, &[&gone]), "Missing");
        assert_eq!(main_label(&document, &[&card, &gone]), "Several components");
    }
}
