//! What the font tests share: the editor on a project of text layers,
//! drawn with the bundled fonts only, so Inter is the one installed family.
//! Where a test needs a longer list of fonts, it gives the picker one
//! (`InspectorState::set_families`).

#![allow(dead_code)]

use egui::{Key, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{settings::Settings, shell::Shell, theme};
use moshionly_core::{NodeId, io, model::NodeData};
use moshionly_render::{AssetLoader, FontFamily, FontLibrary, Renderer};

/// A project with one 800 by 600 scene and a text layer for each of
/// `layers`: its id, its font family and its weight.
pub fn project(layers: &[(&str, &str, u16)]) -> SessionHandle {
    SessionHandle::from_document(document(layers, false))
}

/// The project's document: the scene, the text layers, and with `rect` a
/// 200 by 100 rectangle named "box" at the bottom of the scene.
pub fn document(layers: &[(&str, &str, u16)], rect: bool) -> moshionly_core::Document {
    scene(layers, rect, 800)
}

/// Like [`document`], with a scene `width` wide.
pub fn scene(layers: &[(&str, &str, u16)], rect: bool, width: u32) -> moshionly_core::Document {
    let mut nodes: Vec<String> = layers
        .iter()
        .enumerate()
        .map(|(n, (id, family, weight))| {
            format!(
                r#"{{"id":"{id}","parent":"board","index":"a{n}","type":"text","name":"{id}",
                "content":"Hello","x":40,"y":{y},"font":{{"family":"{family}","weight":{weight}}}}}"#,
                y = 40 + n * 80
            )
        })
        .collect();
    if rect {
        nodes.push(
            r##"{"id":"box","parent":"board","index":"z0","type":"rect","name":"box",
            "x":300,"y":460,"width":200,"height":100,"fill":"#336699"}"##
                .to_owned(),
        );
    }
    io::parse(&format!(
        r##"{{"format":"moshionly","version":1,"name":"Fonts","nodes":[
        {{"id":"board","parent":null,"index":"a0","type":"artboard","name":"Scene",
         "width":{width},"height":600,"fill":"#FFFFFF"}},{}]}}"##,
        nodes.join(",")
    ))
    .expect("the project parses")
}

/// The editor on `layers`, in a 1440 by 900 window.
pub fn harness(layers: &[(&str, &str, u16)]) -> Harness<'static, Shell> {
    harness_on(project(layers))
}

/// The editor on `layers` and a rectangle named "box" (see [`document`]),
/// in a 1440 by 900 window.
pub fn harness_with_box(layers: &[(&str, &str, u16)]) -> Harness<'static, Shell> {
    harness_on(SessionHandle::from_document(document(layers, true)))
}

/// The editor on `session`, in a 1440 by 900 window.
pub fn harness_on(session: SessionHandle) -> Harness<'static, Shell> {
    harness_in(session, Settings::default(), vec2(1440.0, 900.0))
}

/// The editor on `session` with `settings`, in a window of `size`.
pub fn harness_in(
    session: SessionHandle,
    settings: Settings,
    size: egui::Vec2,
) -> Harness<'static, Shell> {
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(settings, session, renderer);
    let mut harness = Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, shell: &mut Shell| {
                shell.show(ui);
            },
            shell,
        );
    harness.run();
    harness
}

pub fn installed(name: &str) -> FontFamily {
    FontFamily {
        name: name.to_owned(),
        weights: vec![400, 700],
        italic: false,
        registered: false,
    }
}

/// Gives the picker these families to list, and selects `ids`.
pub fn select(harness: &mut Harness<'_, Shell>, ids: &[&str], families: &[&str]) {
    let shell = harness.state_mut();
    if !families.is_empty() {
        shell
            .inspector_mut()
            .set_families(families.iter().map(|name| installed(name)).collect());
    }
    shell
        .editor_mut()
        .selection
        .set(ids.iter().map(|id| NodeId::from(*id)));
    harness.run();
}

pub fn font_of(harness: &Harness<'_, Shell>, id: &str) -> (String, u16) {
    let document = harness.state().editor().document();
    match &document.get(&NodeId::from(id)).expect("the layer").data {
        NodeData::Text(text) => (text.font.family.clone(), text.font.weight),
        _ => panic!("{id} is not text"),
    }
}

pub fn family_of(harness: &Harness<'_, Shell>, id: &str) -> String {
    font_of(harness, id).0
}

pub fn undo_label(harness: &Harness<'_, Shell>) -> Option<String> {
    harness.state().editor().undo_label()
}

/// How many undo steps are recorded. An edit still in progress is not one
/// yet.
pub fn steps(harness: &Harness<'_, Shell>) -> usize {
    harness
        .state()
        .editor()
        .session()
        .read(|session| session.undo_steps().len())
}

pub fn press(harness: &mut Harness<'_, Shell>, key: Key) {
    harness.key_press(key);
    harness.run();
}

/// The rows of the open picker: how many families it draws.
pub fn rows(harness: &Harness<'_, Shell>) -> usize {
    harness
        .query_all_by_role(egui::accesskit::Role::ListBoxOption)
        .count()
}

pub fn open_font_field(harness: &mut Harness<'_, Shell>, current: &str) {
    harness.get_by_label(&format!("Font: {current}")).click();
    harness.run();
    // The search is ready for typing.
    harness.get_by_label("Search fonts");
}
