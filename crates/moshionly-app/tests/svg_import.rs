//! SVG in the editor, driven without a window: dropping a file on the
//! canvas, the Import command, pasting SVG code, what is said about what
//! could not come along, and undo.
//!
//! An SVG is read on another thread, so these tests step frames until the
//! layers arrive. A window that is waiting for one keeps asking to be
//! drawn again, so after starting one they use `step`, not `run`, which
//! would wait for the window to settle.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_app::{
    dialogs::{DialogAnswer, Dialogs},
    settings::Settings,
    shell::{Shell, untitled_session},
    theme,
};
use moshionly_core::{NodeId, NodeType};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// A 100 by 60 drawing: a rectangle with round corners and a circle.
const BADGE: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='100' height='60'>\
    <rect id='Plate' width='100' height='60' rx='8' fill='#0D99FF'/>\
    <circle id='Dot' cx='50' cy='30' r='10' fill='#FFFFFF'/></svg>";

/// A drawing with a blur, which cannot be brought in.
const BLURRED: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='50' height='50'>\
    <defs><filter id='f'><feGaussianBlur stdDeviation='2'/></filter></defs>\
    <rect width='10' height='10' filter='url(#f)'/>\
    <rect x='20' width='10' height='10' filter='url(#f)'/>\
    <rect x='40' width='10' height='10' filter='url(#f)'/></svg>";

/// A folder of its own for one test's files, emptied first.
fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("moshionly-app-svg-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// Dialogs that choose `files` when asked for images and SVG.
struct Chooses(Vec<PathBuf>);

impl Dialogs for Chooses {
    fn open_project(&self) -> Option<PathBuf> {
        None
    }

    fn save_project(&self, _suggested_name: &str) -> Option<PathBuf> {
        None
    }

    fn import_images(&self) -> Option<Vec<PathBuf>> {
        None
    }

    fn import_images_or_svg(&self) -> Option<Vec<PathBuf>> {
        Some(self.0.clone())
    }
}

/// A desktop with no file chooser: files are asked for by typing a path.
struct NoChooser;

impl Dialogs for NoChooser {
    fn open_project(&self) -> Option<PathBuf> {
        None
    }

    fn save_project(&self, _suggested_name: &str) -> Option<PathBuf> {
        None
    }

    fn import_images(&self) -> Option<Vec<PathBuf>> {
        None
    }

    fn import_images_or_svg_answer(&self) -> DialogAnswer<Vec<PathBuf>> {
        DialogAnswer::Unavailable
    }
}

/// The editor on a new project, in a 1440 by 900 window.
fn harness() -> Harness<'static, Shell> {
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(Settings::default(), untitled_session(), renderer);
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 900.0))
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

/// Steps frames until `done`, which the other thread's work makes true.
fn wait_for(harness: &mut Harness<'_, Shell>, what: &str, done: impl Fn(&Shell) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "gave up waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
    harness.run();
}

/// Steps frames until no SVG is being read any more. A few frames are
/// stepped first, for what was asked to start the reading.
fn wait_until_read(harness: &mut Harness<'_, Shell>) {
    harness.run_steps(3);
    wait_for(harness, "the SVG to be read", |shell| {
        !shell.is_reading_svg()
    });
}

fn groups(harness: &Harness<'_, Shell>) -> Vec<NodeId> {
    nodes_of(harness, NodeType::Group)
}

fn nodes_of(harness: &Harness<'_, Shell>, ty: NodeType) -> Vec<NodeId> {
    harness
        .state()
        .editor()
        .document()
        .nodes()
        .filter(|node| node.node_type() == ty)
        .map(|node| node.id.clone())
        .collect()
}

/// The group an import made, which is selected.
fn imported(harness: &Harness<'_, Shell>) -> NodeId {
    harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .expect("the group is selected")
}

/// A layer's box in its artboard.
fn layer_box(harness: &Harness<'_, Shell>, id: &NodeId) -> (f64, f64, f64, f64, f64) {
    let document = harness.state().editor().document().clone();
    let layer = document.get(id).unwrap().layer().unwrap().clone();
    (layer.x, layer.y, layer.width, layer.height, layer.scale)
}

fn name_of(harness: &Harness<'_, Shell>, id: &NodeId) -> String {
    let document = harness.state().editor().document().clone();
    document.get(id).unwrap().layer().unwrap().name.clone()
}

/// A file dropped on the window.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

fn drop_on(harness: &mut Harness<'_, Shell>, file: &Path, pointer: Option<Pos2>) {
    match pointer {
        Some(at) => harness.hover_at(at),
        None => harness.event(egui::Event::PointerGone),
    }
    harness
        .input_mut()
        .dropped_files
        .push(std::sync::Arc::new(Dropped(file.to_path_buf())));
    harness.step();
    wait_until_read(harness);
}

fn scene_rect(harness: &Harness<'_, Shell>) -> egui::Rect {
    let editor = harness.state().editor();
    let artboard = editor.artboard().cloned().expect("a scene is open");
    editor.artboard_rect(&artboard).unwrap()
}

#[test]
fn an_svg_dropped_on_the_canvas_is_a_group_named_after_the_file_under_the_pointer() {
    let folder = scratch("drop");
    let file = folder.join("badge.svg");
    std::fs::write(&file, BADGE).unwrap();
    let mut harness = harness();
    let scene = scene_rect(&harness);

    let target = scene.min + vec2(300.0, 200.0);
    let canvas = harness.state().canvas_rect().unwrap();
    let at = harness.state().camera().world_to_screen(canvas, target);
    drop_on(&mut harness, &file, Some(at));
    let group = imported(&harness);
    assert_eq!(name_of(&harness, &group), "badge.svg");
    let (x, y, w, h, scale) = layer_box(&harness, &group);
    assert_eq!((w, h, scale), (100.0, 60.0, 1.0));
    // Its middle is where it was dropped.
    let middle = pos2((x + w / 2.0) as f32, (y + h / 2.0) as f32);
    assert!(
        (middle - vec2(300.0, 200.0)).to_vec2().length() < 1.0,
        "{middle:?}"
    );
    // With the layers inside it.
    let document = harness.state().editor().document().clone();
    let names: Vec<String> = document
        .children(&group, moshionly_core::Family::Layer)
        .iter()
        .map(|id| name_of(&harness, id))
        .collect();
    assert_eq!(names, ["Plate", "Dot"]);

    // Nowhere known: the middle of the scene.
    drop_on(&mut harness, &file, None);
    let group = imported(&harness);
    let (x, y, w, h, _) = layer_box(&harness, &group);
    let middle = pos2((x + w / 2.0) as f32, (y + h / 2.0) as f32);
    let scene_middle = pos2(scene.width() / 2.0, scene.height() / 2.0);
    assert!((middle - scene_middle).length() < 1.0, "{middle:?}");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_import_command_takes_an_svg_and_one_undo_step_removes_it() {
    let folder = scratch("command");
    let file = folder.join("badge.svg");
    std::fs::write(&file, BADGE).unwrap();
    let mut harness = harness();
    harness
        .state_mut()
        .set_dialogs(Box::new(Chooses(vec![file])));
    let before = harness.state().editor().document().nodes().count();

    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
    harness.step();
    wait_until_read(&mut harness);
    let shell = harness.state();
    assert_eq!(groups(&harness).len(), 1);
    // The group, the rectangle and the circle came in together.
    assert_eq!(shell.editor().document().nodes().count(), before + 3);
    assert_eq!(shell.editor().undo_label().as_deref(), Some("Undo Add SVG"));

    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(harness.state().editor().document().nodes().count(), before);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_command_is_named_for_images_and_svg() {
    let mut harness = harness();
    assert!(
        harness
            .state_mut()
            .commands_mut()
            .label(moshionly_app::commands::CommandId::ImportImage)
            .contains("Import image or SVG")
    );
}

#[test]
fn a_typed_path_is_used_when_the_desktop_has_no_file_chooser() {
    let folder = scratch("typed");
    let file = folder.join("badge.svg");
    std::fs::write(&file, BADGE).unwrap();
    let mut harness = harness();
    harness.state_mut().set_dialogs(Box::new(NoChooser));

    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
    harness.run();
    harness.get_by_label("Path").click();
    harness.run();
    harness
        .get_by_label("Path")
        .type_text(&file.display().to_string());
    harness.run();
    harness.get_by_label("Open").click();
    harness.step();
    wait_until_read(&mut harness);
    assert_eq!(groups(&harness).len(), 1);
    assert_eq!(name_of(&harness, &imported(&harness)), "badge.svg");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn pasted_svg_code_becomes_a_group_called_pasted_svg() {
    let mut harness = harness();
    harness.event(egui::Event::Paste(BADGE.to_owned()));
    harness.step();
    wait_until_read(&mut harness);
    assert_eq!(groups(&harness).len(), 1);
    let group = imported(&harness);
    assert_eq!(name_of(&harness, &group), "Pasted SVG");
    // In the middle of the scene.
    let scene = scene_rect(&harness);
    let (x, y, w, h, _) = layer_box(&harness, &group);
    let middle = pos2((x + w / 2.0) as f32, (y + h / 2.0) as f32);
    assert!((middle - pos2(scene.width() / 2.0, scene.height() / 2.0)).length() < 1.0);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Add SVG")
    );
}

#[test]
fn text_that_only_mentions_svg_is_not_pasted_as_a_drawing() {
    let mut harness = harness();
    harness.event(egui::Event::Paste("the <svg> tag draws vectors".to_owned()));
    harness.run();
    assert!(!harness.state().is_reading_svg());
    assert!(groups(&harness).is_empty());
}

#[test]
fn what_could_not_come_along_is_said_in_one_message() {
    let mut harness = harness();
    harness.event(egui::Event::Paste(BLURRED.to_owned()));
    harness.step();
    wait_until_read(&mut harness);
    // The layers came anyway.
    assert_eq!(name_of(&harness, &imported(&harness)), "Pasted SVG");
    assert!(
        harness
            .query_by_label_contains("3 filters were left out.")
            .is_some()
    );
}

#[test]
fn a_file_that_is_not_an_svg_says_so_and_adds_nothing() {
    let folder = scratch("broken");
    let file = folder.join("broken.svg");
    std::fs::write(&file, "this is not markup").unwrap();
    let mut harness = harness();
    let before = harness.state().editor().document().nodes().count();
    drop_on(&mut harness, &file, None);
    assert!(
        harness
            .query_by_label_contains("Could not use broken.svg")
            .is_some()
    );
    assert_eq!(harness.state().editor().document().nodes().count(), before);

    // A file that is not there.
    drop_on(&mut harness, &folder.join("missing.svg"), None);
    assert!(
        harness
            .query_by_label_contains("Could not use missing.svg")
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_drawing_bigger_than_the_scene_is_scaled_down_to_fit_it() {
    let mut harness = harness();
    let scene = scene_rect(&harness);
    let size = scene.width() * 3.0;
    let big = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}'>\
         <rect width='{size}' height='{size}' fill='#336699'/></svg>"
    );
    harness.event(egui::Event::Paste(big));
    harness.step();
    wait_until_read(&mut harness);
    let (_, _, w, h, scale) = layer_box(&harness, &imported(&harness));
    // Its size is the drawing's own; scaled, it takes four fifths of the
    // scene at most.
    assert_eq!((w as f32, h as f32), (size, size));
    assert!(
        w * scale <= f64::from(scene.width()) * 0.8 + 0.01,
        "{scale}"
    );
    assert!(scale < 1.0);
}

/// The middle of a layer in its artboard.
fn middle_of(harness: &Harness<'_, Shell>, id: &NodeId) -> Pos2 {
    let (x, y, w, h, _) = layer_box(harness, id);
    pos2((x + w / 2.0) as f32, (y + h / 2.0) as f32)
}

#[test]
fn several_svgs_dropped_together_do_not_land_on_top_of_one_another() {
    let folder = scratch("several");
    let files: Vec<PathBuf> = ["a", "b", "c"]
        .iter()
        .map(|name| {
            let file = folder.join(format!("{name}.svg"));
            std::fs::write(&file, BADGE).unwrap();
            file
        })
        .collect();
    let mut harness = harness();
    harness.event(egui::Event::PointerGone);
    for file in &files {
        harness
            .input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(file.clone())));
    }
    harness.step();
    wait_until_read(&mut harness);

    let document = harness.state().editor().document().clone();
    let mut found: Vec<(String, Pos2)> = groups(&harness)
        .iter()
        .map(|id| (name_of(&harness, id), middle_of(&harness, id)))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["a.svg", "b.svg", "c.svg"]);
    // Each is 24 further along than the one before, in the order given.
    let (a, b, c) = (found[0].1, found[1].1, found[2].1);
    assert!(((b - a) - vec2(24.0, 24.0)).length() < 0.01, "{a:?} {b:?}");
    assert!(((c - b) - vec2(24.0, 24.0)).length() < 0.01, "{b:?} {c:?}");
    // The last one given is on top and selected.
    let artboard = harness.state().editor().artboard().cloned().unwrap();
    let order: Vec<String> = document
        .children(&artboard, moshionly_core::Family::Layer)
        .iter()
        .map(|id| name_of(&harness, id))
        .collect();
    assert_eq!(order, ["a.svg", "b.svg", "c.svg"]);
    assert_eq!(name_of(&harness, &imported(&harness)), "c.svg");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_svg_dropped_beside_the_scene_goes_into_the_scene() {
    let folder = scratch("beside");
    let file = folder.join("badge.svg");
    std::fs::write(&file, BADGE).unwrap();
    let mut harness = harness();
    // Zoomed out, there is grey canvas beside the scene.
    harness.state_mut().camera_mut().set_zoom(0.3);
    harness.run();
    let scene = scene_rect(&harness);
    let canvas = harness.state().canvas_rect().unwrap();
    let beside = harness
        .state()
        .camera()
        .world_to_screen(canvas, pos2(scene.min.x - 300.0, scene.center().y));
    assert!(canvas.contains(beside), "{beside:?} is not on the canvas");
    drop_on(&mut harness, &file, Some(beside));

    let group = imported(&harness);
    let artboard = harness.state().editor().artboard().cloned().unwrap();
    let document = harness.state().editor().document().clone();
    assert_eq!(document.get(&group).unwrap().parent, Some(artboard));
    // At the scene's left edge, level with the pointer: where it is drawn.
    let middle = middle_of(&harness, &group);
    assert!(
        (middle - pos2(0.0, scene.height() / 2.0)).length() < 1.0,
        "{middle:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}
