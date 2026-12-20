//! Headless screenshots of the editor's interface.
//!
//! Each test renders a piece of the interface with the real theme, without
//! opening a window, in light and dark at 1x and 2x, and writes PNG files (see
//! [`common::output_dir`]). Look at them when you change the theme or a
//! widget. The tests only assert that rendering worked; they do not compare
//! pixels, because graphics adapters differ.
//!
//! The two pictures of the editor in `docs/images` come from here:
//! `editor-light.png` is `shell-light@2x.png` and `editor-dark.png` is
//! `shell-chat-dark@2x.png`. To refresh them after changing the look, run
//!
//! ```text
//! MOSHIONLY_SNAPSHOT_DIR=/tmp/shots cargo test -p moshionly-app --test snapshots
//! ```
//!
//! and copy those two files over.

mod common;

use common::{Variant, assert_rendered, can_render, snapshot};
use egui::vec2;
use moshionly_app::{
    key::Key,
    settings::Settings,
    shell::{InspectorTab, LayersTab, LayoutStyle, Shell},
    theme::{Theme, icons},
    timeline::{Timeline, TimelineState},
    viewport::{
        Artboard, Camera, GradientHandle, GradientHandles, Measurement, OrientedBox, Overlays,
        PenOverlay, Viewport,
    },
    widgets::*,
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Design,
    Animate,
}

fn controls_gallery(ui: &mut egui::Ui) {
    let theme = Theme::of(ui);
    let mut mode = Mode::Design;
    let mut open = true;
    let mut closed = false;
    let mut name = String::from("Hero card");
    let mut query = String::new();
    let mut visible = true;

    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add_space(theme.space.md);
    padded(ui, |ui| {
        segmented(
            ui,
            &mut mode,
            &[(Mode::Design, "Design"), (Mode::Animate, "Animate")],
        );
        ui.add_space(theme.space.md);
        // With icons, as the right panel's tabs have them.
        segmented_segments(
            ui,
            &mut mode,
            &[
                Segment::new(Mode::Design, "Design").icon(icons::PALETTE),
                Segment::new(Mode::Animate, "Animate").icon(icons::WAVE_SINE),
            ],
            false,
        );
        ui.add_space(theme.space.md);
    });

    section(
        ui,
        "Buttons",
        &mut open,
        |ui| {
            ui.add(IconButton::new(icons::PLUS).tooltip("Add"));
            ui.add(IconButton::new(icons::SLIDERS_HORIZONTAL).dimmed(true));
        },
        |ui| {
            control_row(ui, |ui| {
                ui.add(TextButton::primary("Export").icon(icons::EXPORT));
                ui.add(TextButton::new("Secondary"));
                ui.add(TextButton::new("Quiet").kind(ButtonKind::Quiet));
            });
            control_row(ui, |ui| {
                ui.add(IconButton::new(icons::ARROW_U_UP_LEFT));
                ui.add(IconButton::new(icons::MAGNET).selected(true));
                icon_toggle(
                    ui,
                    &mut visible,
                    icons::EYE,
                    icons::EYE_SLASH,
                    "Show or hide",
                );
                ui.add(ToolButton::new(icons::CURSOR, "Select").selected(true));
                ui.add(ToolButton::new(icons::RECTANGLE, "Rectangle"));
            });
        },
    );
    section(
        ui,
        "Text",
        &mut open,
        |_| {},
        |ui| {
            property_row(ui, "Name", |ui| {
                TextField::new(&mut name).show(ui);
            });
            control_row(ui, |ui| {
                search_field(ui, &mut query);
            });
        },
    );
    section(ui, "Collapsed", &mut closed, |_| {}, |_| {});
    divider(ui);

    ListRow::new("Scene 1")
        .icon(icons::FRAME_CORNERS)
        .expanded(true)
        .strong(true)
        .show(ui, |_, _| {});
    ListRow::new("Card")
        .icon(icons::RECTANGLE)
        .depth(1)
        .selected(true)
        .show(ui, |ui, hovered| {
            let mut locked = true;
            let mut hidden = false;
            row_toggle(ui, &mut hidden, icons::EYE_SLASH, icons::EYE, hovered, true);
            row_toggle(
                ui,
                &mut locked,
                icons::LOCK_SIMPLE,
                icons::LOCK_SIMPLE_OPEN,
                hovered,
                true,
            );
        });
    ListRow::new("Title with a long name that will not fit")
        .icon(icons::TEXT_T)
        .depth(1)
        .show(ui, |_, _| {});
    ListRow::new("Hidden photo")
        .icon(icons::IMAGE)
        .depth(1)
        .dimmed(true)
        .show(ui, |_, _| {});
    divider(ui);
    empty_state(
        ui,
        icons::LIGHTNING,
        "No actions yet",
        "Select a layer and add an action to make it move.",
        Some("Add action"),
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Easing {
    Smooth,
    Natural,
    Bounce,
}

fn inputs_gallery(ui: &mut egui::Ui) {
    let theme = Theme::of(ui);
    let mut open = true;
    let (mut x, mut y, mut w, mut h) = (240.0, 340.0, 600.0, 400.0);
    let (mut rotation, mut radius, mut opacity) = (0.0, 32.0, 80.0);
    let (mut start, mut duration) = (0.0, 600.0);
    let mut fill = Rgba::from_hex("#5B5FEF").unwrap();
    let mut stroke = Rgba::from_hex("#1C1C2080").unwrap();
    let mut easing = Easing::Smooth;
    let mut intensity = 50.0;
    let mut tab = 0;

    ui.spacing_mut().item_spacing.y = 0.0;
    padded(ui, |ui| {
        tabs(ui, &mut tab, &[(0, "Layers"), (1, "Assets")]);
    });
    section(
        ui,
        "Position and size",
        &mut open,
        |_| {},
        |ui| {
            control_row(ui, |ui| {
                pair(
                    ui,
                    |ui| {
                        NumericField::new(&mut x, "X").label("X").show(ui);
                    },
                    |ui| {
                        NumericField::new(&mut y, "Y").label("Y").show(ui);
                    },
                );
            });
            control_row(ui, |ui| {
                pair(
                    ui,
                    |ui| {
                        NumericField::new(&mut w, "Width").label("W").show(ui);
                    },
                    |ui| {
                        NumericField::new(&mut h, "Height").label("H").show(ui);
                    },
                );
            });
            control_row(ui, |ui| {
                pair(
                    ui,
                    |ui| {
                        NumericField::new(&mut rotation, "Rotation")
                            .icon(icons::ANGLE)
                            .unit("°")
                            .show(ui);
                    },
                    |ui| {
                        NumericField::new(&mut radius, "Corner radius")
                            .icon(icons::CORNERS_OUT)
                            .mixed(true)
                            .show(ui);
                    },
                );
            });
        },
    );
    section(
        ui,
        "Fill and stroke",
        &mut open,
        |ui| {
            ui.add(IconButton::new(icons::PLUS).tooltip("Add fill"));
        },
        |ui| {
            control_row(ui, |ui| {
                ColorField::new(&mut fill, "Fill").show(ui);
            });
            control_row(ui, |ui| {
                ColorField::new(&mut stroke, "Stroke").show(ui);
            });
            property_row(ui, "Opacity", |ui| {
                slider_with_value(ui, &mut opacity, "Opacity", 0.0..=100.0, "%");
            });
        },
    );
    section(
        ui,
        "Timing",
        &mut open,
        |_| {},
        |ui| {
            control_row(ui, |ui| {
                pair(
                    ui,
                    |ui| {
                        NumericField::new(&mut start, "Start")
                            .icon(icons::TIMER)
                            .unit("ms")
                            .show(ui);
                    },
                    |ui| {
                        NumericField::new(&mut duration, "Duration")
                            .icon(icons::ARROWS_HORIZONTAL)
                            .unit("ms")
                            .show(ui);
                    },
                );
            });
            property_row(ui, "Easing", |ui| {
                Dropdown::new(
                    &mut easing,
                    "Easing",
                    &[
                        (Easing::Smooth, "Smooth"),
                        (Easing::Natural, "Natural"),
                        (Easing::Bounce, "Bounce"),
                    ],
                )
                .icon(icons::WAVE_SINE)
                .show(ui);
            });
            property_row(ui, "Intensity", |ui| {
                slider_with_value(ui, &mut intensity, "Intensity", 0.0..=100.0, "");
            });
        },
    );
    divider(ui);
    ui.add_space(theme.space.lg);

    // Popups, drawn in place so they show up in a still image.
    padded(ui, |ui| {
        popup_frame(ui).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
            ui.set_width(theme.size.menu_width - 8.0);
            menu_heading(ui, "Layer");
            ui.add(MenuItem::new("Duplicate").icon(icons::COPY).shortcut("⌘D"));
            ui.add(
                MenuItem::new("Group selection")
                    .icon(icons::FOLDER_SIMPLE)
                    .shortcut("⌘G")
                    .highlighted(true),
            );
            ui.add(MenuItem::new("Snap to grid").checked(true));
            menu_separator(ui);
            ui.add(
                MenuItem::new("Delete")
                    .icon(icons::TRASH)
                    .shortcut("⌫")
                    .danger(true),
            );
        });
        ui.add_space(theme.space.lg);
        popup_frame(ui)
            .inner_margin(theme.space.lg as i8)
            .show(ui, |ui| {
                color_picker(ui, egui::Id::unique("gallery-picker"), &mut fill);
            });
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Mp4,
    Gif,
    Png,
}

/// A dialog and a stack of toasts over a dimmed backdrop.
fn overlays_gallery() -> impl FnMut(&mut egui::Ui) {
    let mut toasts = Toasts::default();
    toasts.push(Toast::success("Exported launch-teaser.mp4"));
    toasts.push(Toast::error("Could not read hero.png"));
    move |ui| {
        let mut format = Format::Mp4;
        let (mut width, mut height, mut fps) = (1080.0, 1080.0, 60.0);
        let anchor = ui.max_rect().center_bottom() - vec2(0.0, 16.0);
        toasts.show(ui.ctx(), anchor);
        let _ = ModalFrame::new("Export").width(360.0).show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            property_row(ui, "Format", |ui| {
                Dropdown::new(
                    &mut format,
                    "Format",
                    &[
                        (Format::Mp4, "MP4 video"),
                        (Format::Gif, "Animated GIF"),
                        (Format::Png, "PNG sequence"),
                    ],
                )
                .show(ui);
            });
            property_row(ui, "Size", |ui| {
                pair(
                    ui,
                    |ui| {
                        NumericField::new(&mut width, "Width").label("W").show(ui);
                    },
                    |ui| {
                        NumericField::new(&mut height, "Height").label("H").show(ui);
                    },
                );
            });
            property_row(ui, "Frame rate", |ui| {
                NumericField::new(&mut fps, "Frame rate")
                    .unit("fps")
                    .width(96.0)
                    .show(ui);
            });
            modal_footer(ui, |ui| {
                ui.add(TextButton::primary("Export").icon(icons::EXPORT));
                ui.add(TextButton::new("Cancel"));
            });
        });
    }
}

#[test]
fn controls() {
    if !can_render() {
        return;
    }
    let size = vec2(280.0, 760.0);
    for variant in Variant::ALL {
        let (path, image) = snapshot("controls", size, variant, controls_gallery);
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

#[test]
fn inputs() {
    if !can_render() {
        return;
    }
    let size = vec2(280.0, 960.0);
    for variant in Variant::ALL {
        let (path, image) = snapshot("inputs", size, variant, inputs_gallery);
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

#[test]
fn overlays() {
    if !can_render() {
        return;
    }
    let size = vec2(560.0, 400.0);
    for variant in Variant::ALL {
        let (path, image) = snapshot("overlays", size, variant, overlays_gallery());
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// An editor on the demo project that draws with the bundled fonts on the
/// test's own thread, so every frame shows finished pictures.
fn demo_shell() -> Shell {
    demo_shell_in(Settings::default())
}

/// [`demo_shell`] with `settings`.
fn demo_shell_in(settings: Settings) -> Shell {
    let session = moshionly_agent::SessionHandle::open(DEMO).expect("the demo file opens");
    let renderer = moshionly_render::Renderer::new(
        moshionly_render::FontLibrary::bundled(),
        moshionly_render::AssetLoader::default(),
    );
    Shell::headless(settings, session, renderer)
}

/// Settings with the panels floating over the canvas.
fn floating() -> Settings {
    Settings {
        layout: LayoutStyle::Floating,
        ..Settings::default()
    }
}

/// A chat whose only AI is a scripted stand-in for Claude Code, already
/// checked, with keys in memory: nothing reaches a real AI.
fn scripted_chat() -> moshionly_app::chat::Chat {
    use moshionly_app::chat::testing::{ScriptedProvider, ScriptedSource, status, statuses};
    let mut ready = statuses(&[]);
    ready[0] = status(
        "claude-code",
        moshionly_ai::ReadyState::Ready,
        "Claude Code is installed and signed in.",
    )
    .unwrap();
    let source = ScriptedSource::new(ready).with_provider(
        ScriptedProvider::new("claude-code", Vec::new())
            .with_models(vec![moshionly_ai::ModelInfo::new("sonnet", "Sonnet")]),
    );
    let registry = moshionly_ai::ProviderRegistry::new(
        moshionly_ai::AiSettings::default(),
        std::sync::Arc::new(moshionly_ai::MemoryKeyStore::new()),
    );
    let mut chat =
        moshionly_app::chat::Chat::with_source(registry, std::sync::Arc::new(source), None);
    chat.controller_mut().ensure_checked();
    assert!(
        chat.controller_mut()
            .settle(std::time::Duration::from_secs(10)),
        "the stand-in AI was not checked"
    );
    chat
}

/// The whole editor window with the demo project.
#[test]
fn shell() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        shell
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("title"));
        let (path, image) = snapshot("shell", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// The whole editor window with floating panels: the timeline has the
/// rounded corners, hairline and shadow of the side panels, and what it
/// draws at its corners, such as the grey past the end of the tracks at the
/// bottom right, stays inside them. `floating_panels_are_round_in_the_picture`
/// checks the corners' pixels.
#[test]
fn shell_floating() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell_in(floating());
        shell
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("card"));
        let (path, image) = snapshot("shell-floating", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// The Keyboard shortcuts panel over the editor, with every command, and
/// again searched for "figma", which lists the keys that are not Figma's
/// with the reason under each.
#[test]
fn keyboard_shortcuts() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for (name, query) in [("shortcuts", ""), ("shortcuts-differing", "figma")] {
        for variant in Variant::ALL {
            let mut shell = demo_shell();
            shell.shortcuts_mut().open();
            shell.shortcuts_mut().set_query(query);
            let (path, image) = snapshot(name, size, variant, move |ui| {
                shell.show(ui);
            });
            assert_rendered(&image, size, variant);
            println!("wrote {}", path.display());
        }
    }
}

/// The editor with rulers along the top and left of the canvas, docked and
/// floating, with a layer selected so that its extent is marked on them.
#[test]
fn rulers() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for (name, layout) in [
        ("rulers", LayoutStyle::Docked),
        ("rulers-floating", LayoutStyle::Floating),
    ] {
        for variant in Variant::ALL {
            let mut settings = Settings {
                layout,
                ..Settings::default()
            };
            settings.view.rulers = true;
            let mut shell = demo_shell_in(settings);
            shell
                .editor_mut()
                .selection
                .select(moshionly_core::NodeId::from("title"));
            let (path, image) = snapshot(name, size, variant, move |ui| {
                shell.show(ui);
            });
            assert_rendered(&image, size, variant);
            println!("wrote {}", path.display());
        }
    }
}

/// A demo editor with rulers, and the safe-area guides of a video on the
/// scene: a margin of 5% on every side.
fn guided_shell(layout: LayoutStyle) -> Shell {
    let mut settings = Settings {
        layout,
        ..Settings::default()
    };
    settings.view.rulers = true;
    let mut shell = demo_shell_in(settings);
    shell
        .editor_mut()
        .apply(
            "Add guides",
            &[moshionly_core::Edit::set(
                "scene",
                "guides",
                serde_json::json!([
                    { "axis": "vertical", "position": 54 },
                    { "axis": "vertical", "position": 1026 },
                    { "axis": "horizontal", "position": 54 },
                    { "axis": "horizontal", "position": 1026 },
                    { "axis": "vertical", "position": 540 }
                ]),
            )],
        )
        .expect("the guides are added");
    shell
}

/// The guides of a scene over the canvas, with the rulers beside them, docked
/// and floating.
#[test]
fn guides() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for (name, layout) in [
        ("guides", LayoutStyle::Docked),
        ("guides-floating", LayoutStyle::Floating),
    ] {
        for variant in Variant::ALL {
            let mut shell = guided_shell(layout);
            shell
                .editor_mut()
                .selection
                .select(moshionly_core::NodeId::from("card"));
            let (path, image) = snapshot(name, size, variant, move |ui| {
                shell.show(ui);
            });
            assert_rendered(&image, size, variant);
            println!("wrote {}", path.display());
        }
    }
}

/// A guide being pulled out of the left ruler, with its distances from the
/// scene's edges, and one that was clicked and is selected.
#[test]
fn guide_being_dragged() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    for variant in Variant::ALL {
        let mut harness = interactive_with(
            vec2(1100.0, 720.0),
            variant,
            guided_shell(LayoutStyle::Docked),
        );
        let from = harness
            .get_by_label("Ruler down the left side")
            .rect()
            .center();
        let to = {
            let shell = harness.state();
            let canvas = shell.canvas_rect().unwrap();
            shell
                .camera()
                .world_to_screen(canvas, egui::pos2(300.0, 420.0))
        };
        harness.hover_at(from);
        harness.drag_at(from);
        for step in 1..=4 {
            harness.hover_at(from + (to - from) * (step as f32 / 4.0));
            harness.run();
        }
        save_render(&mut harness, "guide-dragged", variant);
        harness.drop_at(to);
        harness.run();
        // A click on the guide selects it, and it shows in the accent colour.
        let on_guide = {
            let shell = harness.state();
            let canvas = shell.canvas_rect().unwrap();
            shell
                .camera()
                .world_to_screen(canvas, egui::pos2(1026.0, 700.0))
        };
        harness.hover_at(on_guide);
        harness.drag_at(on_guide);
        harness.drop_at(on_guide);
        harness.run();
        assert!(harness.state().selected_guide().is_some());
        save_render(&mut harness, "guide-selected", variant);
    }
}

/// The corners of the floating panels, on the pixels of the whole window:
/// where the curve cuts a corner off the picture shows the canvas, or the
/// canvas darkened by the panel's shadow, and a little further in it shows
/// the panel. Nothing the panels draw, such as the grey past the end of the
/// timeline's tracks, shows outside the curve. The panels are lighter than
/// the canvas in both themes, so a leak or a square corner is a lighter
/// pixel where only the canvas or its shadow may be.
#[test]
fn floating_panels_are_round_in_the_picture() {
    use egui::{Pos2, Rect};
    use moshionly_app::shell::ShellLayout;

    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell_in(floating());
        shell
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("card"));
        let theme = if variant.dark {
            Theme::dark()
        } else {
            Theme::light()
        };
        let layout = ShellLayout::arrange(
            Rect::from_min_size(Pos2::ZERO, size),
            &shell.settings().panels,
            &theme.size,
            LayoutStyle::Floating,
        );
        let image = common::render(size, variant, move |ui| {
            shell.show(ui);
        });
        let colour = |at: Pos2| {
            let ppp = variant.pixels_per_point;
            let pixel = image.get_pixel((at.x * ppp) as u32, (at.y * ppp) as u32);
            [pixel[0], pixel[1], pixel[2]].map(f32::from)
        };
        let lightness = |pixel: [f32; 3]| pixel.iter().sum::<f32>() / 3.0;
        let is = |pixel: [f32; 3], expected: egui::Color32| {
            let [r, g, b, _] = expected.to_array();
            pixel
                .iter()
                .zip([r, g, b])
                .all(|(seen, wanted)| (seen - f32::from(wanted)).abs() <= 2.0)
        };
        let canvas = lightness(
            [
                theme.color.canvas.r(),
                theme.color.canvas.g(),
                theme.color.canvas.b(),
            ]
            .map(f32::from),
        );
        let radius = theme.radius.lg;

        for (panel, rect) in [
            ("layers panel", layout.left),
            ("right panel", layout.right),
            ("timeline", layout.timeline),
        ] {
            for (x, dx) in [(rect.left(), 1.0), (rect.right(), -1.0)] {
                for (y, dy) in [(rect.top(), 1.0), (rect.bottom(), -1.0)] {
                    // A point `d` in from the corner along both edges is cut
                    // off by the curve when d is under 0.29 of the radius.
                    let from_corner = |d: f32| Pos2::new(x + dx * d, y + dy * d);
                    let corner = format!("{panel} {} {x},{y}", variant.suffix());
                    for cut in [0.08 * radius, 0.15 * radius] {
                        let seen = colour(from_corner(cut));
                        let brightness = lightness(seen);
                        assert!(
                            brightness <= canvas + 1.0 && brightness >= canvas - 14.0,
                            "{corner}: {seen:?} where the curve cuts the corner off, \
                             and the canvas is {canvas}"
                        );
                    }
                    // Well inside the curve it is the panel's own: its fill,
                    // or the grey past the end of the timeline's tracks.
                    let seen = colour(from_corner(0.6 * radius));
                    assert!(
                        is(seen, theme.color.surface) || is(seen, theme.color.timeline_outside),
                        "{corner}: {seen:?} inside the curve"
                    );
                }
            }
        }
    }
}

/// The editor with the inspector at its narrowest and a gradient-filled
/// layer selected: each stop's position and colour fit side by side.
#[test]
fn narrow_inspector_with_a_gradient() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        shell
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("accent"));
        let (path, image) = snapshot("narrow-inspector-gradient", size, variant, move |ui| {
            shell.panels_mut().right = moshionly_app::theme::Theme::of(ui).size.panel_min;
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// A gradient being edited: the card filled with a three-colour gradient at
/// a slant, selected, with its bar, direction and stops in the Fill section
/// and its handles on the canvas.
#[test]
fn editing_a_gradient() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        let fill = serde_json::json!({
            "type": "linear_gradient",
            "start": [0.1, 0.0],
            "end": [0.9, 1.0],
            "stops": [
                {"offset": 0, "color": "#FFB547"},
                {"offset": 0.45, "color": "#F0447C"},
                {"offset": 1, "color": "#7B61FF"},
            ],
        });
        shell
            .editor_mut()
            .apply("Test", &[moshionly_core::Edit::set("card", "fill", fill)])
            .unwrap();
        shell
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("card"));
        let (path, image) = snapshot("gradient-editing", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// Two layers of different shapes that share a gradient, both selected: the
/// Fill section edits it for both, and says whose shape the angle fits.
#[test]
fn a_gradient_shared_by_layers_of_different_shapes() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        let accent = serde_json::to_value(
            shell
                .editor()
                .document()
                .get(&moshionly_core::NodeId::from("accent"))
                .and_then(|node| node.data.fill().cloned())
                .unwrap(),
        )
        .unwrap();
        shell
            .editor_mut()
            .apply("Test", &[moshionly_core::Edit::set("card", "fill", accent)])
            .unwrap();
        shell.editor_mut().selection.set([
            moshionly_core::NodeId::from("accent"),
            moshionly_core::NodeId::from("card"),
        ]);
        let (path, image) = snapshot("gradient-shared-shapes", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// A fill action whose From and To are gradients, selected in the Animate
/// tab: each end has the bar, direction and stops of the Design tab's Fill.
#[test]
fn a_fill_action_with_gradients() {
    if !can_render() {
        return;
    }
    // Tall, so that the whole of the Values section shows.
    let size = vec2(1440.0, 1100.0);
    for variant in Variant::ALL {
        let document = moshionly_core::io::parse(
            r##"{"format":"moshionly","version":4,"name":"Tint","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":600,"height":400,"duration":2000},
            {"id":"box","parent":"ab","index":"a0","type":"rect","name":"Box","x":100,"y":100,"width":400,"height":200,"fill":"#FF0000"},
            {"id":"tint","parent":"ab","index":"a0","type":"fill","name":"Tint","target":"box","start":0,"end":1000,
             "from":{"type":"linear_gradient","stops":[{"offset":0,"color":"#FFB547"},{"offset":1,"color":"#F0447C"}]},
             "to":{"type":"radial_gradient","center":[0.5,0.5],"radius":[0.5,0.5],"stops":[{"offset":0,"color":"#FFFFFF"},{"offset":0.6,"color":"#0D99FF"},{"offset":1,"color":"#7B61FF"}]}}
            ]}"##,
        )
        .unwrap();
        let renderer = moshionly_render::Renderer::new(
            moshionly_render::FontLibrary::bundled(),
            moshionly_render::AssetLoader::default(),
        );
        let mut shell = Shell::headless(
            Settings::default(),
            moshionly_agent::SessionHandle::from_document(document),
            renderer,
        );
        shell
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("box"));
        shell
            .editor_mut()
            .set_actions([moshionly_core::NodeId::from("tint")]);
        shell.inspector_mut().tab = InspectorTab::Animate;
        let (path, image) = snapshot("fill-action-gradients", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// A radial gradient being edited, with its centre and two radii on the
/// canvas.
#[test]
fn editing_a_radial_gradient() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        let fill = serde_json::json!({
            "type": "radial_gradient",
            "center": [0.35, 0.4],
            "radius": [0.45, 0.3],
            "rotation": 20,
            "stops": [
                {"offset": 0, "color": "#FFFFFF"},
                {"offset": 0.5, "color": "#0D99FF"},
                {"offset": 1, "color": "#7B61FF"},
            ],
        });
        shell
            .editor_mut()
            .apply("Test", &[moshionly_core::Edit::set("card", "fill", fill)])
            .unwrap();
        shell
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("card"));
        let (path, image) = snapshot("gradient-editing-radial", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// The window with the right panel on its Vibe tab, the chat, and the
/// canvas in the Animate mode that was last chosen, showing the card in the
/// middle of its animation.
#[test]
fn shell_with_chat() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        shell.set_chat(scripted_chat());
        // Agents can connect, as in the app; any free port will do.
        shell.serve_agents(0);
        shell.panels_mut().chat_open = true;
        shell.inspector_mut().tab = InspectorTab::Animate;
        let editor = shell.editor_mut();
        editor
            .selection
            .select(moshionly_core::NodeId::from("card"));
        // The amount is counting up and the dot popping in.
        editor.set_playhead(1700.0);
        let (path, image) = snapshot("shell-chat", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// Which tab the right panel shows, for the pictures of the tab strip.
#[derive(Clone, Copy)]
enum RightTab {
    Design,
    Animate,
    Vibe,
}

impl RightTab {
    const ALL: [Self; 3] = [Self::Design, Self::Animate, Self::Vibe];

    fn name(self) -> &'static str {
        match self {
            Self::Design => "design",
            Self::Animate => "animate",
            Self::Vibe => "vibe",
        }
    }
}

/// The demo window with the right panel `right` points wide, showing `tab`,
/// in the layout `style`. A layer is selected so that the inspector has
/// something to show.
fn right_tab_shell(tab: RightTab, right: f32, style: LayoutStyle) -> Shell {
    let mut shell = demo_shell_in(Settings {
        layout: style,
        panels: moshionly_app::shell::PanelSizes {
            right,
            ..moshionly_app::shell::PanelSizes::default()
        },
        ..Settings::default()
    });
    shell
        .editor_mut()
        .selection
        .select(moshionly_core::NodeId::from("card"));
    match tab {
        RightTab::Design => {}
        RightTab::Animate => shell.inspector_mut().tab = InspectorTab::Animate,
        RightTab::Vibe => {
            shell.set_chat(scripted_chat());
            shell.panels_mut().chat_open = true;
        }
    }
    shell
}

/// The right panel's tab strip on each of its three tabs, in the whole
/// docked window, at the default width and at the narrowest. The panel's
/// left edge is on the same pixels on every tab, and so is the strip's.
///
/// Pictures: `right-tabs-{design,animate,vibe}-{default,min}-<variant>.png`.
#[test]
fn right_panel_tabs() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    let sizes = &Theme::light().size;
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    for variant in Variant::ALL {
        for (width_name, right) in [
            ("default", moshionly_app::shell::PanelSizes::default().right),
            ("min", sizes.panel_min),
        ] {
            let panel = moshionly_app::shell::ShellLayout::arrange(
                window,
                &moshionly_app::shell::PanelSizes {
                    right,
                    ..moshionly_app::shell::PanelSizes::default()
                },
                sizes,
                LayoutStyle::Docked,
            )
            .right;
            assert_eq!(panel.width(), right);
            // The panel's edge and its padding before the strip, down the
            // height of the strip: the same on every tab. (The strip itself
            // differs, as another tab is raised.)
            let ppp = variant.pixels_per_point;
            let edge = [
                (panel.left() - 4.0) * ppp,
                panel.top() * ppp,
                (panel.left() + 16.0) * ppp,
                (panel.top() + 50.0) * ppp,
            ]
            .map(|point| point.round() as u32);
            let mut bands = Vec::new();
            for tab in RightTab::ALL {
                let mut shell = right_tab_shell(tab, right, LayoutStyle::Docked);
                let name = format!("right-tabs-{}-{width_name}", tab.name());
                let (path, image) = snapshot(&name, size, variant, move |ui| {
                    shell.show(ui);
                });
                assert_rendered(&image, size, variant);
                println!("wrote {}", path.display());
                let [x0, y0, x1, y1] = edge;
                bands.push(image::imageops::crop_imm(&image, x0, y0, x1 - x0, y1 - y0).to_image());
            }
            let first = bands[0].clone();
            let flat = first.pixels().all(|pixel| *pixel == *first.get_pixel(0, 0));
            assert!(
                !flat,
                "{width_name} {}: the edge is in the band",
                variant.suffix()
            );
            for (band, tab) in bands.iter().zip(RightTab::ALL).skip(1) {
                assert!(
                    *band == first,
                    "{width_name} {}: the panel's edge is not where it is on the Design \
                     tab, with {} showing",
                    variant.suffix(),
                    tab.name()
                );
            }
        }
    }
}

/// The floating layout with Vibe showing, at the default width: the tab
/// strip with its names, in a panel with rounded corners.
///
/// Picture: `right-tabs-vibe-floating-<variant>.png`.
#[test]
fn right_panel_tabs_floating_with_vibe() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = right_tab_shell(
            RightTab::Vibe,
            moshionly_app::shell::PanelSizes::default().right,
            LayoutStyle::Floating,
        );
        let (path, image) = snapshot("right-tabs-vibe-floating", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// The Animate tab with the title's letter-by-letter action selected: its
/// timing, easing curve and settings, with the timeline below and the
/// canvas in the middle of the animation.
#[test]
fn animate_tab() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        shell.inspector_mut().tab = InspectorTab::Animate;
        let editor = shell.editor_mut();
        editor
            .selection
            .select(moshionly_core::NodeId::from("title"));
        editor.set_actions([moshionly_core::NodeId::from("titlein")]);
        editor.set_playhead(900.0);
        let (path, image) = snapshot("animate", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// A move made on the canvas: its path drawn over the card, and its values
/// and overshooting easing in the Animate tab.
#[test]
fn animate_move() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        shell.inspector_mut().tab = InspectorTab::Animate;
        let editor = shell.editor_mut();
        editor.selection.select(moshionly_core::NodeId::from("dot"));
        editor.set_playhead(2000.0);
        let added = editor
            .add_actions(moshionly_core::NodeType::Move, 0.0)
            .expect("a move is added");
        let id = added[0].clone();
        editor
            .apply(
                "Set the move",
                &[
                    moshionly_core::Edit::set(
                        id.clone(),
                        "to",
                        serde_json::json!({"x": -380, "y": -200}),
                    ),
                    moshionly_core::Edit::set(
                        id.clone(),
                        "easing",
                        serde_json::json!({"type": "overshoot", "intensity": 60}),
                    ),
                ],
            )
            .expect("the move is set");
        editor.set_playhead(2400.0);
        let (path, image) = snapshot("animate-move", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// An action that plays again: the Animate tab's Repeat rows (four plays,
/// back and forth, with a pause) and the faint copies of its bar on the
/// timeline, with an arrow on the plays that run backwards. At the default
/// width of the right panel and at the narrowest.
///
/// Pictures: `animate-repeat-{default,min}-<variant>.png`.
#[test]
fn animate_repeat() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    let sizes = &Theme::light().size;
    for variant in Variant::ALL {
        for (width_name, right) in [
            ("default", moshionly_app::shell::PanelSizes::default().right),
            ("min", sizes.panel_min),
        ] {
            let mut shell = demo_shell_in(Settings {
                panels: moshionly_app::shell::PanelSizes {
                    right,
                    ..moshionly_app::shell::PanelSizes::default()
                },
                ..Settings::default()
            });
            shell.inspector_mut().tab = InspectorTab::Animate;
            let editor = shell.editor_mut();
            editor.selection.select(moshionly_core::NodeId::from("dot"));
            let pop = moshionly_core::NodeId::from("dotin");
            editor
                .apply(
                    "Repeat",
                    &[
                        moshionly_core::Edit::set(pop.clone(), "repeat", serde_json::json!(4)),
                        moshionly_core::Edit::set(
                            pop.clone(),
                            "alternate",
                            serde_json::json!(true),
                        ),
                        moshionly_core::Edit::set(
                            pop.clone(),
                            "repeat_gap",
                            serde_json::json!(250),
                        ),
                    ],
                )
                .expect("the repeat is set");
            // A spinner that never stops, to see a loop to the end.
            let spin = editor
                .add_actions(moshionly_core::NodeType::Rotate, 0.0)
                .expect("a turn is added");
            editor
                .apply(
                    "Spin",
                    &[
                        moshionly_core::Edit::set(spin[0].clone(), "to", serde_json::json!(360)),
                        moshionly_core::Edit::set(
                            spin[0].clone(),
                            "repeat",
                            serde_json::json!("forever"),
                        ),
                        moshionly_core::Edit::set(
                            spin[0].clone(),
                            "easing",
                            serde_json::json!({"type": "linear"}),
                        ),
                    ],
                )
                .expect("the turn is set");
            editor.set_actions([pop]);
            editor.set_playhead(2300.0);
            let name = format!("animate-repeat-{width_name}");
            let (path, image) = snapshot(&name, size, variant, move |ui| {
                shell.show(ui);
            });
            assert_rendered(&image, size, variant);
            println!("wrote {}", path.display());
        }
    }
}

/// An action with no length cannot repeat: where the Repeat rows would be,
/// a line says it needs a length. At the narrowest right panel.
///
/// Pictures: `animate-repeat-no-length-<variant>.png`.
#[test]
fn animate_repeat_without_length() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell_in(Settings {
            panels: moshionly_app::shell::PanelSizes {
                right: Theme::light().size.panel_min,
                ..moshionly_app::shell::PanelSizes::default()
            },
            ..Settings::default()
        });
        shell.inspector_mut().tab = InspectorTab::Animate;
        let editor = shell.editor_mut();
        editor.selection.select(moshionly_core::NodeId::from("dot"));
        let pop = moshionly_core::NodeId::from("dotin");
        editor
            .apply(
                "Length",
                &[moshionly_core::Edit::set(
                    pop.clone(),
                    "end",
                    serde_json::json!(1400),
                )],
            )
            .expect("the length is set");
        editor.set_actions([pop]);
        let (path, image) = snapshot("animate-repeat-no-length", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// Components: the demo's card made a main component, two instances of it
/// on a second artboard (one smaller and playing later), the Components
/// list in the layers panel, and the selected instance's Component section
/// with its bar on the timeline.
#[test]
fn components() {
    if !can_render() {
        return;
    }
    use moshionly_core::{Edit, NodeId, Point, build};
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        let editor = shell.editor_mut();
        let card = NodeId::from("card");
        let document = editor.document().clone();
        let (_, edits) = build::make_component(&document, std::slice::from_ref(&card))
            .expect("the card becomes a component");
        editor.apply("Create component", &edits).unwrap();
        let document = editor.document().clone();
        let (copies, edits) = build::add_artboard(&document, "Copies", 1080.0, 1080.0).unwrap();
        editor.apply("Add artboard", &edits).unwrap();
        let mut place = |at: Point| {
            let document = editor.document().clone();
            let (instance, edits) =
                build::add_instance(&document, &card, &copies, &build::Place::Last, at).unwrap();
            editor.apply("Insert instance", &edits).unwrap();
            instance
        };
        place(Point::new(240.0, 120.0));
        let small = place(Point::new(390.0, 620.0));
        editor
            .apply(
                "Resize and delay",
                &[Edit::update(
                    small.clone(),
                    [
                        ("width", serde_json::json!(300)),
                        ("height", serde_json::json!(200)),
                        ("time_offset", serde_json::json!(300)),
                    ],
                )],
            )
            .unwrap();
        editor.selection.select(small);
        editor.follow_selection();
        shell.set_layers_tab(LayersTab::Components);
        let (path, image) = snapshot("components", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// Effects: the dot with all five (a shadow, a blur, a warm glow, grain
/// and a directional blur), selected, with the Effects section listing
/// them. The window is tall enough to show the whole inspector, and
/// narrow enough that the canvas's picture stays within the texture size
/// every graphics adapter allows.
#[test]
fn effects() {
    if !can_render() {
        return;
    }
    let size = vec2(1280.0, 1300.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        let editor = shell.editor_mut();
        let dot = moshionly_core::NodeId::from("dot");
        editor
            .apply(
                "Give the dot every effect",
                &[moshionly_core::Edit::update(
                    dot.clone(),
                    [
                        (
                            "shadow",
                            serde_json::json!({ "color": "#00000040", "y": 12, "blur": 24 }),
                        ),
                        ("blur", serde_json::json!(2)),
                        (
                            "glow",
                            serde_json::json!({ "color": "#FFD60ACC", "radius": 36, "spread": 4 }),
                        ),
                        (
                            "noise",
                            serde_json::json!({ "amount": 0.35, "size": 2, "animated": false }),
                        ),
                        (
                            "directional_blur",
                            serde_json::json!({ "amount": 6, "angle": 30 }),
                        ),
                    ],
                )],
            )
            .expect("the effects are set");
        editor.selection.select(dot);
        let (path, image) = snapshot("effects", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// Lines and arrows: an arrow selected with its two end handles, its length
/// and angle in the Design panel and its start and end styles under Stroke,
/// beside an arrow with an open head and a dot at its start.
#[test]
fn arrows() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 1100.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        let editor = shell.editor_mut();
        let artboard = editor.artboard_at(egui::pos2(100.0, 100.0)).unwrap();
        let mut draw = |tool, from: (f32, f32), to: (f32, f32)| {
            editor
                .add_line(
                    tool,
                    egui::pos2(from.0, from.1),
                    egui::pos2(to.0, to.1),
                    Some(&artboard),
                )
                .expect("the line is drawn")
        };
        let main = draw(
            moshionly_app::shell::Tool::Arrow,
            (120.0, 700.0),
            (520.0, 560.0),
        );
        let open = draw(
            moshionly_app::shell::Tool::Line,
            (120.0, 820.0),
            (520.0, 820.0),
        );
        let style = |id: &moshionly_core::NodeId, stroke: serde_json::Value| {
            moshionly_core::Edit::set(id.clone(), "stroke", stroke)
        };
        editor
            .apply(
                "Style the arrows",
                &[
                    style(
                        &main,
                        serde_json::json!({ "paint": "#0D99FF", "width": 6, "start_style": "circle" }),
                    ),
                    style(
                        &open,
                        serde_json::json!({
                            "paint": "#E17055", "width": 4,
                            "start_style": "diamond", "end_style": "line_arrow"
                        }),
                    ),
                ],
            )
            .expect("the arrows are styled");
        editor.selection.select(main);
        let (path, image) = snapshot("arrows", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// The editor with the inspector at its narrowest and an arrow selected,
/// with a long name on each end: the Start and End menus show as much of the
/// style's name as the width allows, and the swap button is not in their way.
#[test]
fn narrow_inspector_with_an_arrow() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        let editor = shell.editor_mut();
        let artboard = editor.artboard_at(egui::pos2(100.0, 100.0)).unwrap();
        let id = editor
            .add_line(
                moshionly_app::shell::Tool::Arrow,
                egui::pos2(120.0, 700.0),
                egui::pos2(520.0, 560.0),
                Some(&artboard),
            )
            .expect("the arrow is drawn");
        editor
            .apply(
                "Style the arrow",
                &[moshionly_core::Edit::set(
                    id.clone(),
                    "stroke",
                    serde_json::json!({
                        "paint": "#0D99FF", "width": 4,
                        "start_style": "reversed_triangle", "end_style": "triangle_arrow"
                    }),
                )],
            )
            .expect("the arrow is styled");
        editor.selection.select(id);
        let (path, image) = snapshot("narrow-inspector-arrow", size, variant, move |ui| {
            shell.panels_mut().right = moshionly_app::theme::Theme::of(ui).size.panel_min;
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// Made-up video frames, so the snapshot needs no `ffmpeg`: an evening
/// gradient whose light drifts with the moment of the file.
struct FakeFrames;

impl moshionly_render::VideoFrames for FakeFrames {
    fn frame(
        &self,
        request: &moshionly_render::VideoRequest<'_>,
    ) -> Result<moshionly_render::skia_safe::Image, String> {
        let (width, height) = (96u32, 54u32);
        let drift = request.time_ms / 4000.0;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let across = x as f64 / f64::from(width) + drift;
                let down = f64::from(y) / f64::from(height);
                let sun = (1.0 - ((across - 0.6).powi(2) + (down - 0.55).powi(2)).sqrt() * 2.5)
                    .clamp(0.0, 1.0);
                let channel = |base: f64, glow: f64| ((base + glow * sun) * 255.0).min(255.0) as u8;
                rgba.extend([
                    channel(0.35 + 0.3 * down, 0.6),
                    channel(0.25 + 0.15 * down, 0.5),
                    channel(0.55 - 0.25 * down, 0.2),
                    255,
                ]);
            }
        }
        moshionly_render::video::image_from_rgba(width, height, rgba)
    }
}

/// Video and sound: a reel with a video layer drawn from made-up frames,
/// selected with its Video section in the inspector, a title that fades
/// in over it, and on the timeline the video's clip and the scene's sound.
#[test]
fn media() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    let reel = r##"{"format":"moshionly","version":3,"name":"Beach reel","nodes":[
        {"id":"reel","parent":null,"index":"a0","type":"artboard","name":"Reel",
         "width":1080,"height":1080,"fill":"#14161C","duration":6000},
        {"id":"beach","parent":"reel","index":"a0","type":"video","name":"Beach at dusk",
         "source":"/fake/Beach at dusk.mp4","x":60,"y":200,"width":960,"height":540,
         "corner_radius":32,"start":500,"end":5000,"trim_start":1200,"volume":0.8},
        {"id":"title","parent":"reel","index":"a1","type":"text","content":"Summer reel",
         "x":60,"y":800,"font_size":96,"fill":"#FFFFFF"},
        {"id":"fade","parent":"reel","index":"a0","type":"fade_in","target":"title",
         "start":1000,"end":1800},
        {"id":"music","parent":"reel","index":"a1","type":"audio","name":"Music",
         "source":"/fake/music.mp3","start":0,"end":6000},
        {"id":"waves","parent":"reel","index":"a2","type":"audio",
         "source":"/fake/waves.wav","start":2500,"end":5500,"volume":0.5}
    ]}"##;
    for variant in Variant::ALL {
        let document = moshionly_core::io::parse(reel).expect("the reel parses");
        let renderer = moshionly_render::Renderer::new(
            moshionly_render::FontLibrary::bundled(),
            moshionly_render::AssetLoader::default().with_video(std::sync::Arc::new(FakeFrames)),
        );
        let mut shell = Shell::headless(
            Settings::default(),
            moshionly_agent::SessionHandle::from_document(document),
            renderer,
        );
        shell
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("beach"));
        let (path, image) = snapshot("media", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// The canvas on its own: two artboards without pictures, and one of every
/// overlay.
#[test]
fn viewport() {
    if !can_render() {
        return;
    }
    let size = vec2(640.0, 400.0);
    for variant in Variant::ALL {
        let mut camera = Camera {
            center: egui::pos2(700.0, 500.0),
            zoom: 0.3,
        };
        let (path, image) = snapshot("viewport", size, variant, move |ui| {
            let rect = ui.ctx().content_rect();
            let artboards = [
                Artboard {
                    key: Key::new("one"),
                    name: "Scene 1",
                    rect: egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1080.0, 1080.0)),
                    texture: None,
                    texture_rect: None,
                    fill: egui::Color32::WHITE,
                    selected: true,
                },
                Artboard {
                    key: Key::new("two"),
                    name: "A second scene with a name too long to fit above it",
                    rect: egui::Rect::from_min_size(egui::pos2(1240.0, 0.0), vec2(400.0, 1080.0)),
                    texture: None,
                    texture_rect: None,
                    fill: egui::Color32::from_rgb(0x18, 0x18, 0x1E),
                    selected: false,
                },
            ];
            let rect_at = |x: f32, y: f32, w: f32, h: f32| {
                egui::Rect::from_min_size(egui::pos2(x, y), vec2(w, h))
            };
            let overlays = Overlays {
                outlines: vec![OrientedBox::from_rect(rect_at(120.0, 700.0, 160.0, 160.0))],
                selection: Some(OrientedBox::new(rect_at(320.0, 180.0, 560.0, 320.0), -12.0)),
                line: None,
                show_size: true,
                hover: Some(OrientedBox::from_rect(rect_at(1300.0, 140.0, 280.0, 200.0))),
                marquee: Some(rect_at(60.0, 640.0, 420.0, 320.0)),
                guides: vec![
                    [egui::pos2(540.0, -80.0), egui::pos2(540.0, 1160.0)],
                    [egui::pos2(-80.0, 540.0), egui::pos2(1160.0, 540.0)],
                ],
                measurements: vec![Measurement {
                    from: egui::pos2(1080.0, 800.0),
                    to: egui::pos2(1240.0, 800.0),
                    label: "160".to_owned(),
                }],
                pen: Some(PenOverlay {
                    path: vec![
                        egui::pos2(1340.0, 900.0),
                        egui::pos2(1440.0, 760.0),
                        egui::pos2(1540.0, 940.0),
                    ],
                    anchors: vec![egui::pos2(1340.0, 900.0), egui::pos2(1440.0, 760.0)],
                    handles: vec![[egui::pos2(1440.0, 760.0), egui::pos2(1500.0, 740.0)]],
                    closing: false,
                }),
                points: None,
                editing: None,
                gradient: Some(GradientHandles {
                    points: vec![
                        (
                            GradientHandle::Start,
                            egui::pos2(380.0, 230.0),
                            egui::Color32::from_rgb(0xFF, 0xB5, 0x47),
                        ),
                        (
                            GradientHandle::End,
                            egui::pos2(800.0, 450.0),
                            egui::Color32::from_rgb(0x7B, 0x61, 0xFF),
                        ),
                    ],
                    lines: vec![[egui::pos2(380.0, 230.0), egui::pos2(800.0, 450.0)]],
                    ellipse: Vec::new(),
                }),
                paths: vec![(
                    (0..=24)
                        .map(|n| {
                            let t = n as f32 / 24.0;
                            egui::pos2(160.0 + 420.0 * t, 960.0 - 300.0 * t * (2.0 - t))
                        })
                        .collect(),
                    vec![egui::pos2(160.0, 960.0), egui::pos2(580.0, 660.0)],
                )],
            };
            Viewport::new(&mut camera)
                .artboards(&artboards)
                .overlays(&overlays)
                .show(ui, rect);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// The timeline on its own, with the demo project's actions.
#[test]
fn timeline() {
    if !can_render() {
        return;
    }
    let size = vec2(1100.0, 280.0);
    for variant in Variant::ALL {
        let document = moshionly_core::io::load(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../moshionly-core/examples/demo.moshi"
        ))
        .expect("the demo file loads");
        let artboard = document.artboards()[0].clone();
        let duration = moshionly_core::eval::duration_of(&document, &artboard).unwrap();
        let mut groups = moshionly_app::editor::timeline::timeline_groups(
            &document,
            &artboard,
            &Default::default(),
        );
        groups[1].collapsed = true;
        groups[2].hidden = true;
        let selection = [groups[0].bars[0].key.clone()];
        let selected_group = groups[0].key.clone();
        let mut state = TimelineState::default();
        let (path, image) = snapshot("timeline", size, variant, move |ui| {
            let rect = ui.ctx().content_rect();
            Timeline::new(&mut state, &groups)
                .selection(&selection)
                .selected_group(Some(&selected_group))
                .playhead(1200.0)
                .duration(duration)
                .looping(true)
                .show(ui, rect);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
}

/// The tool bar with its shapes menu open, cut out of the whole window: the
/// tiles, the caret held highlighted, and the menu above the bar with the
/// current shape checked.
#[test]
fn tool_bar_menu() {
    tool_bar_menu_picture("tool-bar-menu", Settings::default());
}

/// The same with the docked timeline dragged up to its limit, which leaves
/// no room above the bar: the menu opens under the bar, over the top of the
/// timeline.
#[test]
fn tool_bar_menu_at_the_timelines_limit() {
    let settings = Settings {
        panels: moshionly_app::shell::PanelSizes {
            timeline: 10_000.0,
            ..moshionly_app::shell::PanelSizes::default()
        },
        ..Settings::default()
    };
    tool_bar_menu_picture("tool-bar-menu-squeezed", settings);
}

/// Opens the shapes menu in the editor with `settings` and writes the bar
/// and the menu, cut out of the window, as `<name>-<variant>.png`.
fn tool_bar_menu_picture(name: &str, settings: Settings) {
    use egui_kittest::{Harness, kittest::Queryable as _};
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut harness = Harness::builder()
            .with_size(size)
            .with_pixels_per_point(variant.pixels_per_point)
            .with_theme(if variant.dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            })
            .with_context_setup(moshionly_app::theme::install)
            .wgpu()
            .build_ui_state(
                |root, shell: &mut Shell| {
                    // The whole surface, as the window has it (see `common`).
                    let full = root.ctx().content_rect();
                    let mut window = root.new_child(egui::UiBuilder::new().max_rect(full));
                    window.set_clip_rect(full);
                    shell.show(&mut window);
                },
                demo_shell_in(settings.clone()),
            );
        harness.run_steps(4);
        harness.get_by_label("Shapes").click();
        // The pointer leaves, so the picture shows the menu at rest.
        harness.hover_at(egui::pos2(4.0, size.y - 4.0));
        harness.run_steps(4);
        let bar = harness
            .get_by_label("Select")
            .rect()
            .union(harness.get_by_label("Text").rect());
        // The first and the last row, so that the whole menu is in the cut.
        let menu = ["Rectangle", "Import video or sound…"]
            .into_iter()
            .flat_map(|row| harness.get_all_by_label(row))
            .map(|node| node.rect())
            .fold(bar, egui::Rect::union);
        let area = menu.expand(40.0);
        let image = harness.render().expect("render snapshot");
        assert_rendered(&image, size, variant);
        let ppp = variant.pixels_per_point;
        let crop = image::imageops::crop_imm(
            &image,
            (area.left() * ppp) as u32,
            (area.top() * ppp) as u32,
            (area.width() * ppp) as u32,
            (area.height() * ppp) as u32,
        )
        .to_image();
        let path = common::output_dir().join(format!("{name}-{}.png", variant.suffix()));
        crop.save(&path).expect("write snapshot");
        println!("wrote {}", path.display());
    }
}

/// Projects opened lately, for the Actions panel's Recent list. The files
/// are not there: the panel only lists their names.
fn recent_projects() -> Vec<std::path::PathBuf> {
    ["Product launch", "Alignment study", "Brand intro"]
        .map(|name| std::path::PathBuf::from(format!("/Projects/{name}.moshi")))
        .to_vec()
}

/// Opens the Actions panel with ⌘P, and lets it settle.
fn open_actions(harness: &mut egui_kittest::Harness<'_, Shell>) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::P);
    harness.run_steps(6);
    assert!(harness.state_mut().actions_mut().is_open());
}

/// Where the Actions panel is, as drawn in the last frame.
fn actions_rect(harness: &egui_kittest::Harness<'_, Shell>) -> egui::Rect {
    harness
        .ctx
        .memory(|memory| memory.area_rect(egui::Id::unique("moshionly-actions-panel")))
        .expect("the Actions panel is open")
}

/// The Actions panel and the tool bar under it, which has the tile that
/// opens it, with room around them.
fn actions_area(harness: &egui_kittest::Harness<'_, Shell>) -> egui::Rect {
    use egui_kittest::kittest::Queryable as _;
    let bar = harness
        .get_by_label("Select")
        .rect()
        .union(harness.get_by_label("Actions").rect());
    actions_rect(harness).union(bar).expand(28.0)
}

/// The Actions panel open over the editor, as ⌘P opens it: on File, with
/// its commands and the recent projects, above the tool bar and its tile.
#[test]
fn actions_panel() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let settings = Settings {
            recent: recent_projects(),
            ..Settings::default()
        };
        let mut harness = interactive_with(size, variant, demo_shell_in(settings));
        open_actions(&mut harness);
        // The pointer is away, so that no line is lit.
        harness.hover_at(egui::pos2(4.0, size.y - 4.0));
        harness.run_steps(4);
        save_render(&mut harness, "actions-panel", variant);
    }
}

/// The panel with something typed: matching commands of every category, the
/// first one lit, and the project whose name matches after them.
#[test]
fn actions_panel_search() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let settings = Settings {
            recent: recent_projects(),
            ..Settings::default()
        };
        let mut shell = demo_shell_in(settings);
        shell.editor_mut().selection.set(
            ["title", "raised", "dot"]
                .map(moshionly_core::NodeId::from)
                .to_vec(),
        );
        let mut harness = interactive_with(size, variant, shell);
        open_actions(&mut harness);
        harness.get_by_label("Search actions…").type_text("align");
        harness.hover_at(egui::pos2(4.0, size.y - 4.0));
        harness.run_steps(6);
        let area = actions_area(&harness);
        save_area(&mut harness, "actions-panel-search", variant, area);
    }
}

/// The dialogs of round 3 over the window: Export and Connect an agent (with
/// the server on a free port).
#[test]
fn connection_dialogs() {
    if !can_render() {
        return;
    }
    let size = vec2(1280.0, 820.0);
    for (name, export) in [("dialog-export", true), ("dialog-connect", false)] {
        for variant in Variant::ALL {
            let mut shell = demo_shell();
            if export {
                shell.open_export_dialog();
            } else {
                shell.serve_agents(0);
                shell.open_connect_dialog();
            }
            let (path, image) = snapshot(name, size, variant, move |ui| {
                shell.show(ui);
            });
            assert_rendered(&image, size, variant);
            println!("wrote {}", path.display());
        }
    }
}

/// A computer of the snapshots' own for Home: a Projects folder and a
/// cache in a scratch folder, and a clock that stands still, so "Edited 3
/// hours ago" reads the same every time.
#[derive(Clone)]
struct SnapshotDesk {
    root: std::path::PathBuf,
    now: std::time::SystemTime,
}

impl moshionly_app::home::Desktop for SnapshotDesk {
    fn projects_folder(&self) -> Option<std::path::PathBuf> {
        Some(self.root.join("Moshionly"))
    }

    fn cache_folder(&self) -> Option<std::path::PathBuf> {
        Some(self.root.join("cache"))
    }

    fn recovery_folder(&self) -> Option<std::path::PathBuf> {
        Some(self.root.join("recovery"))
    }

    fn reveal(&self, _path: &std::path::Path) -> Result<(), String> {
        Ok(())
    }

    fn trash(&self, _path: &std::path::Path) -> Result<(), String> {
        Err("not in a snapshot".to_owned())
    }

    fn now(&self) -> std::time::SystemTime {
        self.now
    }
}

impl SnapshotDesk {
    /// An empty desk in a scratch folder named after `name`.
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "moshionly-snapshot-home-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Moshionly")).unwrap();
        Self {
            root,
            now: std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000),
        }
    }

    /// Writes `json` as a project at `path`, last changed `age` seconds
    /// before the desk's clock.
    fn project(&self, path: &std::path::Path, json: &str, age: u64) -> std::path::PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, json).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(self.now - std::time::Duration::from_secs(age))
            .unwrap();
        path.to_owned()
    }

    /// A handful of projects of different shapes, one from another folder
    /// and one that cannot be read.
    fn with_projects(name: &str) -> Self {
        let desk = Self::new(name);
        let folder = desk.root.join("Moshionly");
        let demo = std::fs::read_to_string(DEMO).unwrap();
        desk.project(&folder.join("Launch day.moshi"), &demo, 20 * 60);
        desk.project(
            &folder.join("Logo sting.moshi"),
            r##"{"format":"moshionly","version":4,"name":"Logo sting","nodes":[
            {"id":"s","parent":null,"index":"a0","type":"artboard","width":1920,"height":1080,"fill":"#14141A","duration":3000},
            {"id":"ring","parent":"s","index":"a0","type":"ellipse","x":760,"y":340,"width":400,"height":400,"fill":"#5B5FEF"},
            {"id":"hole","parent":"s","index":"a1","type":"ellipse","x":860,"y":440,"width":200,"height":200,"fill":"#14141A"},
            {"id":"bar","parent":"s","index":"a2","type":"rect","x":660,"y":800,"width":600,"height":24,"corner_radius":12,"fill":"#F0447C"}
            ]}"##,
            3 * 3600,
        );
        desk.project(
            &folder.join("Summer sale story.moshi"),
            r##"{"format":"moshionly","version":4,"name":"Summer sale story","nodes":[
            {"id":"s","parent":null,"index":"a0","type":"artboard","width":1080,"height":1920,
             "fill":{"type":"linear_gradient","start":[0.5,0],"end":[0.5,1],"stops":[{"offset":0,"color":"#FFB547"},{"offset":1,"color":"#F0447C"}]}},
            {"id":"sun","parent":"s","index":"a0","type":"ellipse","x":340,"y":420,"width":400,"height":400,"fill":"#FFF3D6"},
            {"id":"t","parent":"s","index":"a1","type":"text","x":120,"y":1100,"fill":"#FFFFFF","content":"Summer sale","font":{"weight":700},"font_size":120}
            ]}"##,
            26 * 3600,
        );
        desk.project(
            &folder.join("Onboarding.moshi"),
            r##"{"format":"moshionly","version":4,"name":"Onboarding","nodes":[
            {"id":"s","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080,"fill":"#E9F5EE"},
            {"id":"a","parent":"s","index":"a0","type":"rect","x":140,"y":200,"width":800,"height":180,"corner_radius":28,"fill":"#FFFFFF"},
            {"id":"b","parent":"s","index":"a1","type":"rect","x":140,"y":450,"width":800,"height":180,"corner_radius":28,"fill":"#FFFFFF"},
            {"id":"c","parent":"s","index":"a2","type":"rect","x":140,"y":700,"width":520,"height":120,"corner_radius":60,"fill":"#0E9F86"}
            ]}"##,
            4 * 86_400,
        );
        desk.project(
            &folder.join("Old draft.moshi"),
            "not a project",
            40 * 86_400,
        );
        desk
    }

    /// The recent files: a project in another folder.
    fn recent(&self) -> Vec<std::path::PathBuf> {
        let demo = std::fs::read_to_string(DEMO).unwrap();
        vec![self.project(
            &self.root.join("Client work/Product teaser.moshi"),
            &demo.replace("Launch day", "Product teaser"),
            2 * 86_400,
        )]
    }
}

/// A shell on `desk`, started as the app starts: on Home.
fn home_shell(desk: &SnapshotDesk, recent: Vec<std::path::PathBuf>, open: Option<&str>) -> Shell {
    let renderer = moshionly_render::Renderer::new(
        moshionly_render::FontLibrary::bundled(),
        moshionly_render::AssetLoader::default(),
    );
    let settings = Settings {
        recent,
        ..Settings::default()
    };
    let mut shell = Shell::headless(settings, moshionly_app::shell::untitled_session(), renderer);
    shell.set_desktop(Box::new(desk.clone()));
    // The room the Mac's window buttons take, as in the app.
    shell.use_top_bar_as_title_bar(76.0);
    let project = open.map(|name| desk.root.join("Moshionly").join(name));
    shell.start(project.as_deref());
    if project.is_some() {
        shell.go_home();
    }
    shell
}

/// Draws `shell` with its thumbnails in: every frame waits for the ones
/// the frame before asked for.
fn with_pictures(shell: &mut Shell, ui: &mut egui::Ui) {
    shell.show(ui);
    assert!(shell.wait_for_home_pictures(ui.ctx(), std::time::Duration::from_secs(60)));
}

/// Home with several projects, one from another folder and one that
/// cannot be read, with a project open behind it.
#[test]
fn home() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    let desk = SnapshotDesk::with_projects("full");
    for variant in Variant::ALL {
        let mut shell = home_shell(&desk, desk.recent(), Some("Launch day.moshi"));
        let (path, image) = snapshot("home", size, variant, move |ui| {
            with_pictures(&mut shell, ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
    let _ = std::fs::remove_dir_all(&desk.root);
}

/// Home before there are any projects, in a smaller window.
#[test]
fn home_empty() {
    if !can_render() {
        return;
    }
    let size = vec2(1100.0, 720.0);
    let desk = SnapshotDesk::new("empty");
    for variant in Variant::ALL {
        let mut shell = home_shell(&desk, Vec::new(), None);
        let (path, image) = snapshot("home-empty", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
    let _ = std::fs::remove_dir_all(&desk.root);
}

/// Home with a search that finds nothing.
#[test]
fn home_search_finds_nothing() {
    if !can_render() {
        return;
    }
    let size = vec2(1100.0, 720.0);
    let desk = SnapshotDesk::with_projects("search");
    for variant in Variant::ALL {
        let mut shell = home_shell(&desk, Vec::new(), None);
        shell.home_query_mut().push_str("zebra");
        let (path, image) = snapshot("home-search-nothing", size, variant, move |ui| {
            shell.show(ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
    let _ = std::fs::remove_dir_all(&desk.root);
}

/// A card's menu open, in a narrower window where fewer cards fit a row.
#[test]
fn home_card_menu() {
    if !can_render() {
        return;
    }
    let size = vec2(1100.0, 720.0);
    let desk = SnapshotDesk::with_projects("menu");
    let card = desk.root.join("Moshionly/Logo sting.moshi");
    for variant in Variant::ALL {
        let mut shell = home_shell(&desk, desk.recent(), None);
        let card = card.clone();
        let (path, image) = snapshot("home-card-menu", size, variant, move |ui| {
            egui::Popup::open_id(ui.ctx(), moshionly_app::home::card_menu_id(&card));
            with_pictures(&mut shell, ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
    }
    let _ = std::fs::remove_dir_all(&desk.root);
}

/// The demo in a window of `size` that takes clicks and keys, as a
/// person's would, and renders in `variant`.
fn interactive(size: egui::Vec2, variant: Variant) -> egui_kittest::Harness<'static, Shell> {
    interactive_with(size, variant, demo_shell())
}

/// [`interactive`] on `shell`.
fn interactive_with(
    size: egui::Vec2,
    variant: Variant,
    shell: Shell,
) -> egui_kittest::Harness<'static, Shell> {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(size)
        .with_pixels_per_point(variant.pixels_per_point)
        .with_theme(if variant.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        })
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(moshionly_app::theme::install)
        .wgpu()
        .build_ui_state(
            |ui, shell: &mut Shell| {
                shell.show(ui);
            },
            shell,
        );
    harness.run();
    harness
}

/// Renders `harness` and writes it as `<name>-<variant>.png`.
fn save_render(harness: &mut egui_kittest::Harness<'_, Shell>, name: &str, variant: Variant) {
    let image = harness.render().expect("render snapshot");
    let path = common::output_dir().join(format!("{name}-{}.png", variant.suffix()));
    image.save(&path).expect("write snapshot");
    let size = harness.ctx.content_rect().size();
    assert_rendered(&image, size, variant);
    println!("wrote {}", path.display());
}

/// The top bar while the project's name is being changed, and with a
/// name that was refused, typed and entered the way a person would.
#[test]
fn top_bar_rename() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    for (name, typed) in [
        ("top-bar-rename", None),
        ("top-bar-rename-refused", Some("Launch/day")),
    ] {
        for variant in Variant::ALL {
            let mut harness = interactive(vec2(1100.0, 300.0), variant);
            harness.state_mut().start_project_rename();
            harness.run();
            if let Some(typed) = typed {
                harness.get_by_label("Project name").type_text(typed);
                harness.run();
                harness.key_press(egui::Key::Enter);
                harness.run();
            }
            save_render(&mut harness, name, variant);
        }
    }
}

/// A scene's name being changed on the canvas, after a double-click on it.
#[test]
fn scene_rename() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    for variant in Variant::ALL {
        let mut harness = interactive(vec2(1100.0, 720.0), variant);
        let name = {
            let shell = harness.state();
            let scene = moshionly_core::NodeId::from("scene");
            let rect = shell.editor().artboard_rect(&scene).unwrap();
            let canvas = shell.canvas_rect().unwrap();
            let corner = shell.camera().world_to_screen(canvas, rect.min);
            egui::pos2(corner.x + 12.0, corner.y - 11.0)
        };
        harness.hover_at(name);
        harness.step();
        for _ in 0..2 {
            for pressed in [true, false] {
                harness.event(egui::Event::PointerButton {
                    pos: name,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                harness.step();
            }
        }
        harness.run();
        // The picture is of the field, not of a click that missed.
        harness.get_by_label("Scene name");
        save_render(&mut harness, "scene-rename", variant);
    }
}

/// Leaves the work on "Launch day" behind as a crash does, copied
/// `minutes` before the desk's clock, and returns the project's file.
fn crashed_work(desk: &SnapshotDesk, minutes: u64) -> std::path::PathBuf {
    let project = desk.root.join("Moshionly/Launch day.moshi");
    let document = moshionly_core::io::load(&project).unwrap();
    let (recovery, _) =
        moshionly_app::recovery::Recovery::start(&desk.root.join("recovery")).unwrap();
    let at = desk.now - std::time::Duration::from_secs(minutes * 60);
    recovery
        .slot()
        .write(&document, Some(&project), at)
        .unwrap();
    // The app ended: the lock is let go and the copy stays.
    drop(recovery);
    // The file was last saved well before the work was copied.
    for copy in std::fs::read_dir(desk.root.join("recovery"))
        .unwrap()
        .flatten()
    {
        if copy.path().extension().is_some_and(|e| e == "moshi") {
            let file = std::fs::File::options()
                .write(true)
                .open(copy.path())
                .unwrap();
            file.set_modified(at).unwrap();
        }
    }
    project
}

/// The question after a crash, over Home and over the editor, and with
/// another project waiting behind it.
#[test]
fn recover_after_a_crash() {
    if !can_render() {
        return;
    }
    let size = vec2(1100.0, 720.0);
    for (name, open, more) in [
        ("recover-home", None, false),
        ("recover-editor", Some("Launch day.moshi"), false),
        ("recover-two", None, true),
    ] {
        let desk = SnapshotDesk::with_projects(name);
        crashed_work(&desk, 4);
        if more {
            // Work on a project that was never saved, a day older.
            let (older, _) =
                moshionly_app::recovery::Recovery::start(&desk.root.join("recovery")).unwrap();
            let document = moshionly_app::shell::new_document();
            let at = desk.now - std::time::Duration::from_secs(26 * 3600);
            older.slot().write(&document, None, at).unwrap();
            drop(older);
        }
        for variant in Variant::ALL {
            // The copy is offered once: each variant asks again of the
            // same files, which the shell below holds until it is dropped.
            let mut shell = home_shell(&desk, Vec::new(), None);
            if let Some(file) = open {
                shell.open_path(&desk.root.join("Moshionly").join(file));
            }
            assert!(shell.recovery_offers() >= 1);
            let (path, image) = snapshot(name, size, variant, move |ui| {
                with_pictures(&mut shell, ui);
            });
            assert_rendered(&image, size, variant);
            println!("wrote {}", path.display());
        }
        let _ = std::fs::remove_dir_all(&desk.root);
    }
}

/// The question about an earlier copy of a project that has a newer one,
/// with two more projects waiting behind it.
#[test]
fn recover_an_earlier_copy() {
    if !can_render() {
        return;
    }
    let size = vec2(1100.0, 720.0);
    for variant in Variant::ALL {
        // Answering the first question removes its files, so each variant
        // has a desk of its own.
        let desk = SnapshotDesk::with_projects("recover-earlier");
        crashed_work(&desk, 15);
        crashed_work(&desk, 4);
        for hours in [26, 50] {
            let (older, _) =
                moshionly_app::recovery::Recovery::start(&desk.root.join("recovery")).unwrap();
            let document = moshionly_app::shell::new_document();
            let at = desk.now - std::time::Duration::from_secs(hours * 3600);
            older.slot().write(&document, None, at).unwrap();
            drop(older);
        }
        let mut shell = home_shell(&desk, Vec::new(), None);
        assert_eq!(shell.recovery_offers(), 4);
        // The newest copy of the project is answered; the earlier one is next.
        shell.discard_recovery();
        let (path, image) = snapshot("recover-earlier", size, variant, move |ui| {
            with_pictures(&mut shell, ui);
        });
        assert_rendered(&image, size, variant);
        println!("wrote {}", path.display());
        let _ = std::fs::remove_dir_all(&desk.root);
    }
}

/// Home after the question was closed with Escape: the message that says
/// how to get it back.
#[test]
fn recover_put_off() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(1100.0, 720.0);
    for variant in Variant::ALL {
        let desk = SnapshotDesk::with_projects("recover-put-off");
        crashed_work(&desk, 4);
        let shell = home_shell(&desk, Vec::new(), None);
        let mut harness = interactive_with(size, variant, shell);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(8);
        harness.get_by_label_contains("To be asked again");
        save_render(&mut harness, "recover-put-off", variant);
        let _ = std::fs::remove_dir_all(&desk.root);
    }
}

/// The Actions panel's File commands, with autosave's switch among them.
#[test]
fn actions_panel_file_with_autosave() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    for variant in Variant::ALL {
        // A window the editor can have: 960 by 600 is its smallest.
        let mut harness = interactive(vec2(1100.0, 720.0), variant);
        open_actions(&mut harness);
        harness.get_by_label("Turn autosave off");
        save_render(&mut harness, "actions-panel-file-autosave", variant);
    }
}

/// The demo whose headline is set in `family`, a font nobody has here, and
/// which draws with `fonts`.
fn demo_with_a_missing_font(fonts: moshionly_render::FontLibrary) -> Shell {
    demo_with_a_missing_font_in(fonts, Settings::default())
}

/// [`demo_with_a_missing_font`] with these settings.
fn demo_with_a_missing_font_in(fonts: moshionly_render::FontLibrary, settings: Settings) -> Shell {
    let session = moshionly_agent::SessionHandle::open(DEMO).expect("the demo file opens");
    let renderer = moshionly_render::Renderer::new(fonts, moshionly_render::AssetLoader::default());
    let mut shell = Shell::headless(settings, session, renderer);
    // Two fonts a client might send that this computer does not have.
    for (id, family, weight) in [
        ("title", "Brand Serif Display", 700),
        ("raised", "Brand Script", 400),
    ] {
        shell
            .editor_mut()
            .apply(
                "Change font",
                &[moshionly_core::Edit::set(
                    id,
                    "font",
                    serde_json::json!({ "family": family, "weight": weight }),
                )],
            )
            .expect("the font changes");
    }
    shell
}

/// The Font field's picker, open on the demo's headline with the fonts
/// installed on this computer, each name drawn in its own typeface. What a
/// computer has differs, and so does the picture; it shows the layout.
#[test]
fn font_picker() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    for (name, typed, arrows) in [("font-picker", "", 0), ("font-picker-search", "mono", 1)] {
        for variant in Variant::ALL {
            let mut shell = demo_shell_in_system_fonts();
            shell
                .editor_mut()
                .selection
                .select(moshionly_core::NodeId::from("title"));
            // Fonts picked lately, as far as this computer has them.
            shell.inspector_mut().set_recent_fonts(
                ["Helvetica Neue", "Georgia", "Menlo"]
                    .map(String::from)
                    .to_vec(),
            );
            let mut harness = interactive_with(vec2(1100.0, 760.0), variant, shell);
            harness.get_by_label("Font: Inter").click();
            harness.run_steps(6);
            if !typed.is_empty() {
                harness.get_by_label("Search fonts").type_text(typed);
                harness.run_steps(6);
            }
            for _ in 0..arrows {
                harness.key_press(egui::Key::ArrowDown);
                harness.run_steps(2);
            }
            // The names that were on screen have had time to be drawn.
            harness.run_steps(12);
            save_render(&mut harness, name, variant);
        }
    }
}

/// The demo with the fonts installed on this computer.
fn demo_shell_in_system_fonts() -> Shell {
    let session = moshionly_agent::SessionHandle::open(DEMO).expect("the demo file opens");
    let renderer = moshionly_render::Renderer::new(
        moshionly_render::FontLibrary::with_system_fonts(),
        moshionly_render::AssetLoader::default(),
    );
    Shell::headless(Settings::default(), session, renderer)
}

/// The notice over the canvas when the project uses fonts this computer
/// lacks, and the dialog it opens, once with one replacement chosen.
#[test]
fn missing_fonts() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    for variant in Variant::ALL {
        let shell = demo_with_a_missing_font(moshionly_render::FontLibrary::bundled());
        let mut harness = interactive_with(vec2(1100.0, 720.0), variant, shell);
        harness.get_by_label("2 fonts are missing");
        save_render(&mut harness, "missing-fonts-notice", variant);

        // The notice stays out of the way of a scene's name and of the
        // tool bar in the floating layout and in the least window, too, and
        // a message stacks above it.
        for (name, size, layout) in [
            (
                "missing-fonts-notice-floating",
                vec2(1100.0, 720.0),
                LayoutStyle::Floating,
            ),
            (
                "missing-fonts-notice-least",
                vec2(960.0, 600.0),
                LayoutStyle::Docked,
            ),
        ] {
            let settings = Settings {
                layout,
                ..Settings::default()
            };
            let shell =
                demo_with_a_missing_font_in(moshionly_render::FontLibrary::bundled(), settings);
            let mut other = interactive_with(size, variant, shell);
            other
                .state_mut()
                .toast(moshionly_app::widgets::Toast::info("Saved to Documents"));
            other.run_steps(4);
            save_render(&mut other, name, variant);
        }

        harness.get_by_label("Replace fonts…").click();
        harness.run_steps(4);
        save_render(&mut harness, "replace-fonts", variant);

        harness
            .get_by_label_contains("Replacement for Brand Serif Display")
            .click();
        harness.run_steps(4);
        harness.get_by_label("Search fonts").type_text("inter");
        harness.run_steps(4);
        harness.key_press(egui::Key::Enter);
        harness.run_steps(4);
        save_render(&mut harness, "replace-fonts-chosen", variant);
    }
}

/// The picker inside the Replace fonts dialog, with the fonts installed on
/// this computer.
#[test]
fn replace_fonts_picker() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    for variant in Variant::ALL {
        let shell = demo_with_a_missing_font(moshionly_render::FontLibrary::with_system_fonts());
        let mut harness = interactive_with(vec2(1100.0, 900.0), variant, shell);
        harness.get_by_label("Replace fonts…").click();
        harness.run_steps(4);
        harness
            .get_by_label_contains("Replacement for Brand Script")
            .click();
        harness.run_steps(16);
        save_render(&mut harness, "replace-fonts-picker", variant);
    }
}

/// The demo's scene is at the origin; this is where a point of it is on
/// screen.
fn on_screen(harness: &egui_kittest::Harness<'_, Shell>, world: egui::Pos2) -> egui::Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell.camera().world_to_screen(canvas, world)
}

/// A right click at `at`, which opens the canvas menu.
fn right_click_at(harness: &mut egui_kittest::Harness<'_, Shell>, at: egui::Pos2) {
    harness.hover_at(at);
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(6);
}

/// Opens a canvas menu as `open` does and writes the menu, cut out of the
/// window, as `<name>-<variant>.png`. `open` returns labels of lines the cut
/// must include.
fn canvas_menu_picture(
    name: &str,
    open: impl Fn(&mut egui_kittest::Harness<'static, Shell>) -> Vec<&'static str>,
) {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 1100.0);
    for variant in Variant::ALL {
        let mut harness = interactive(size, variant);
        let labels = open(&mut harness);
        // The cut takes in the nearest of each label: the menu's line.
        let mut area: Option<egui::Rect> = None;
        for label in labels {
            for node in harness.get_all_by_label(label) {
                let rect = node.rect();
                area = Some(area.map_or(rect, |sum| sum.union(rect)));
            }
        }
        let area = area.expect("the menu has lines").expand(28.0);
        let image = harness.render().expect("render snapshot");
        assert_rendered(&image, size, variant);
        let ppp = variant.pixels_per_point;
        let crop = image::imageops::crop_imm(
            &image,
            (area.left().max(0.0) * ppp) as u32,
            (area.top().max(0.0) * ppp) as u32,
            (area.width().min(size.x - area.left().max(0.0)) * ppp) as u32,
            (area.height().min(size.y - area.top().max(0.0)) * ppp) as u32,
        )
        .to_image();
        let path = common::output_dir().join(format!("{name}-{}.png", variant.suffix()));
        crop.save(&path).expect("write snapshot");
        println!("wrote {}", path.display());
    }
}

/// The menu of a right click on a layer, in the Design tab.
#[test]
fn canvas_menu_layer() {
    canvas_menu_picture("canvas-menu-layer", |harness| {
        let at = on_screen(harness, egui::pos2(400.0, 650.0));
        right_click_at(harness, at);
        // The pointer rests away from the menu, so the picture shows it at
        // rest.
        harness.hover_at(egui::pos2(4.0, 1090.0));
        harness.run_steps(4);
        vec!["Cut", "Rename layer"]
    });
}

/// The same menu with the pointer resting on a line that cannot run, which
/// says why.
#[test]
fn canvas_menu_greyed_line() {
    use egui_kittest::kittest::Queryable as _;
    canvas_menu_picture("canvas-menu-reason", |harness| {
        let at = on_screen(harness, egui::pos2(400.0, 650.0));
        right_click_at(harness, at);
        let line = harness.get_by_label("Detach instance").rect().center();
        harness.hover_at(line);
        harness.run_steps(40);
        vec!["Send to back", "Select an instance to detach."]
    });
}

/// The menu of a right click on a layer in the Animate tab, with the list
/// of actions to add open beside its Add action line.
#[test]
fn canvas_menu_animate() {
    use egui_kittest::kittest::Queryable as _;
    canvas_menu_picture("canvas-menu-animate", |harness| {
        harness.key_press(egui::Key::M);
        harness.run();
        harness.state_mut().editor_mut().set_playhead(2000.0);
        harness.run();
        let at = on_screen(harness, egui::pos2(400.0, 650.0));
        right_click_at(harness, at);
        // The line in the menu, not the button of the same name in the tab.
        let line = harness
            .get_all_by_label("Add action")
            .map(|node| node.rect())
            .min_by(|a, b| (a.left() - at.x).abs().total_cmp(&(b.left() - at.x).abs()))
            .expect("Add action is in the menu");
        harness.hover_at(line.center());
        harness.run_steps(20);
        vec!["Cut", "Rename layer", "Fade in", "Hide"]
    });
}

/// The menu of a right click on a scene's name.
#[test]
fn canvas_menu_scene() {
    canvas_menu_picture("canvas-menu-scene", |harness| {
        let corner = {
            let rect = harness
                .state()
                .editor()
                .artboard_rect(&moshionly_core::NodeId::from("scene"))
                .unwrap();
            on_screen(harness, rect.min)
        };
        right_click_at(harness, egui::pos2(corner.x + 12.0, corner.y - 11.0));
        harness.hover_at(egui::pos2(4.0, 1090.0));
        harness.run_steps(4);
        vec!["Rename scene", "Delete scene"]
    });
}

/// The menu of a right click on the empty canvas.
#[test]
fn canvas_menu_empty_canvas() {
    canvas_menu_picture("canvas-menu-canvas", |harness| {
        let at = on_screen(harness, egui::pos2(100.0, 100.0));
        right_click_at(harness, at);
        harness.hover_at(egui::pos2(4.0, 1090.0));
        harness.run_steps(4);
        vec!["Paste here", "Zoom to fit"]
    });
}

/// The menu of a right click inside two selected scenes: what takes one
/// scene is greyed out, and the pointer rests on Export, which says why.
#[test]
fn canvas_menu_several_scenes() {
    use egui_kittest::kittest::Queryable as _;
    canvas_menu_picture("canvas-menu-several-scenes", |harness| {
        // A second scene: the first one's copy.
        let corner = {
            let rect = harness
                .state()
                .editor()
                .artboard_rect(&moshionly_core::NodeId::from("scene"))
                .unwrap();
            on_screen(harness, rect.min)
        };
        right_click_at(harness, egui::pos2(corner.x + 12.0, corner.y - 11.0));
        harness.get_by_label("Duplicate scene").click();
        harness.run_steps(6);
        let scenes = harness.state().editor().document().artboards().to_vec();
        harness
            .state_mut()
            .editor_mut()
            .selection
            .set(scenes.iter().cloned());
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Num1);
        harness.run();
        let inside = {
            let rect = harness.state().editor().artboard_rect(&scenes[0]).unwrap();
            on_screen(harness, rect.min + vec2(100.0, 100.0))
        };
        right_click_at(harness, inside);
        let line = harness.get_by_label("Export this scene…").rect().center();
        harness.hover_at(line);
        harness.run_steps(40);
        vec![
            "Rename scene",
            "Delete scene",
            "Select one scene to export.",
        ]
    });
}

/// The Design tab with the row of align buttons at the top, for three layers
/// of the card, in the whole docked window at the default width of the
/// right panel and at its narrowest.
///
/// Pictures: `design-align-row-{default,min}-<variant>.png`.
#[test]
fn design_align_row() {
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        for (name, narrow) in [("default", false), ("min", true)] {
            let mut shell = demo_shell();
            shell.editor_mut().selection.set(
                ["title", "raised", "dot"]
                    .map(moshionly_core::NodeId::from)
                    .to_vec(),
            );
            let (path, image) = snapshot(
                &format!("design-align-row-{name}"),
                size,
                variant,
                move |ui| {
                    if narrow {
                        shell.panels_mut().right = Theme::of(ui).size.panel_min;
                    }
                    shell.show(ui);
                },
            );
            assert_rendered(&image, size, variant);
            println!("wrote {}", path.display());
        }
    }
}

/// The menu behind the row's last button with one layer selected: what
/// spaces layers out is greyed out, and the pointer rests on a line that
/// says why.
#[test]
fn design_align_more_menu() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        shell
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("dot"));
        let mut harness = interactive_with(size, variant, shell);
        harness.get_by_label("Space out and tidy up").click();
        harness.run_steps(8);
        let line = harness
            .get_by_label("Distribute vertical spacing")
            .rect()
            .center();
        harness.hover_at(line);
        harness.run_steps(40);
        let labels = [
            "Align left",
            "Space out and tidy up",
            "Tidy up",
            "Select three or more layers to space out.",
        ];
        let mut area: Option<egui::Rect> = None;
        for label in labels {
            for node in harness.get_all_by_label(label) {
                let rect = node.rect();
                area = Some(area.map_or(rect, |sum| sum.union(rect)));
            }
        }
        let area = area.expect("the menu has lines").expand(40.0);
        let image = harness.render().expect("render snapshot");
        assert_rendered(&image, size, variant);
        let ppp = variant.pixels_per_point;
        let crop = image::imageops::crop_imm(
            &image,
            (area.left().max(0.0) * ppp) as u32,
            (area.top().max(0.0) * ppp) as u32,
            (area.width().min(size.x - area.left().max(0.0)) * ppp) as u32,
            (area.height().min(size.y - area.top().max(0.0)) * ppp) as u32,
        )
        .to_image();
        let path = common::output_dir().join(format!("design-align-more-{}.png", variant.suffix()));
        crop.save(&path).expect("write snapshot");
        println!("wrote {}", path.display());
    }
}

/// The menu of a right click on layers with its Arrange list open, three
/// layers of the card selected, the pointer on a line that says what it
/// does.
#[test]
fn canvas_menu_arrange() {
    use egui_kittest::kittest::Queryable as _;
    canvas_menu_picture("canvas-menu-arrange", |harness| {
        harness.state_mut().editor_mut().selection.set(
            ["title", "raised", "dot"]
                .map(moshionly_core::NodeId::from)
                .to_vec(),
        );
        harness.run_steps(4);
        let on_title = on_screen(harness, egui::pos2(300.0, 425.0));
        right_click_at(harness, on_title);
        let arrange = harness.get_by_label("Arrange").rect().center();
        harness.hover_at(arrange);
        harness.run_steps(12);
        // The line in the menu, not the button of the same name in the tab.
        let line = harness
            .get_all_by_label("Distribute horizontal spacing")
            .next()
            .expect("the list is open")
            .rect()
            .center();
        harness.hover_at(line);
        harness.run_steps(40);
        vec![
            "Cut",
            "Rename layer",
            "Tidy up",
            "Make the gaps between the layers equal, from left to right. The outer two stay put.",
        ]
    });
}

/// The Actions panel on its Arrange page, three layers of the card selected,
/// the pointer on the longest line: the lines of the page are as wide as
/// each other, so the hover colour and the column of shortcuts end at the
/// same edge.
#[test]
fn actions_panel_arrange() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut shell = demo_shell();
        shell.editor_mut().selection.set(
            ["title", "raised", "dot"]
                .map(moshionly_core::NodeId::from)
                .to_vec(),
        );
        let mut harness = interactive_with(size, variant, shell);
        open_actions(&mut harness);
        // The category in the panel, not the button of the same name in the
        // tab: the one nearest the panel's top left.
        let panel = actions_rect(&harness);
        let inside = |harness: &egui_kittest::Harness<'_, Shell>, label: &str| {
            harness
                .get_all_by_label(label)
                .map(|node| node.rect())
                .find(|rect| panel.contains(rect.center()))
                .unwrap_or_else(|| panic!("no line called {label}"))
        };
        let arrange = inside(&harness, "Arrange").center();
        harness.hover_at(arrange);
        harness.run_steps(6);
        // The pointer rests on the line for a moment, not long enough for
        // its tooltip, which would cover the lines under it.
        let line = inside(&harness, "Distribute horizontal spacing").center();
        harness.hover_at(line);
        harness.run_steps(6);
        let area = actions_area(&harness);
        save_area(&mut harness, "actions-panel-arrange", variant, area);
    }
}

/// The layers panel after Use as mask on the demo's accent bar, which masks
/// the layers above it in the card: the mask group is open, and the bar at
/// its foot has the mask icon. Then the menu of a right click on the group's
/// row, with Use as mask and Remove mask.
///
/// Pictures: `mask-layers-panel-<variant>.png`, `mask-layers-menu-<variant>.png`.
#[test]
fn mask_in_the_layers_panel() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut harness = interactive(size, variant);
        harness
            .state_mut()
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("accent"));
        harness.run_steps(4);
        let shortcut = moshionly_app::commands::CommandId::UseAsMask
            .shortcut()
            .expect("it has a shortcut");
        harness.key_press_modifiers(shortcut.modifiers, shortcut.logical_key);
        harness.run_steps(6);
        // The mask itself selected, as a click on its row would.
        harness
            .state_mut()
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("accent"));
        harness.run_steps(6);

        // The rows of the layers panel, not the timeline's of the same names.
        let row = |harness: &egui_kittest::Harness<'_, Shell>, label: &str| {
            harness
                .get_all_by_role_and_label(egui::accesskit::Role::ListItem, label)
                .map(|node| node.rect())
                .min_by(|a, b| a.top().total_cmp(&b.top()))
                .unwrap_or_else(|| panic!("no row called {label}"))
        };
        let panel = row(&harness, "Launch day")
            .union(row(&harness, "Accent"))
            .expand2(vec2(12.0, 28.0));
        save_crop(&mut harness, panel, size, variant, "mask-layers-panel");

        let group = row(&harness, "Mask group").center();
        right_click_at(&mut harness, group);
        // From the group's row to the menu's last line, Delete, with room
        // below it for the menu's bottom edge.
        let menu = harness
            .get_by_label("Remove mask")
            .rect()
            .union(harness.get_by_label("Duplicate").rect())
            .union(harness.get_by_label("Send to back").rect())
            .union(harness.get_by_label("Delete").rect())
            .union(row(&harness, "Mask group"))
            .expand(28.0);
        save_crop(&mut harness, menu, size, variant, "mask-layers-menu");
    }
}

/// Writes `area` of the window, rendered as `variant`, as
/// `<name>-<variant>.png`.
fn save_crop(
    harness: &mut egui_kittest::Harness<'_, Shell>,
    area: egui::Rect,
    size: egui::Vec2,
    variant: Variant,
    name: &str,
) {
    let image = harness.render().expect("render snapshot");
    assert_rendered(&image, size, variant);
    let ppp = variant.pixels_per_point;
    let crop = image::imageops::crop_imm(
        &image,
        (area.left().max(0.0) * ppp) as u32,
        (area.top().max(0.0) * ppp) as u32,
        (area.width().min(size.x - area.left().max(0.0)) * ppp) as u32,
        (area.height().min(size.y - area.top().max(0.0)) * ppp) as u32,
    )
    .to_image();
    let path = common::output_dir().join(format!("{name}-{}.png", variant.suffix()));
    crop.save(&path).expect("write snapshot");
    println!("wrote {}", path.display());
}

/// Writes the part `area` (in points) of what `harness` shows as
/// `<name>-<variant>.png`.
fn save_area(
    harness: &mut egui_kittest::Harness<'_, Shell>,
    name: &str,
    variant: Variant,
    area: egui::Rect,
) {
    let image = harness.render().expect("render snapshot");
    let size = harness.ctx.content_rect().size();
    assert_rendered(&image, size, variant);
    let area = area.intersect(harness.ctx.content_rect());
    let ppp = variant.pixels_per_point;
    let crop = image::imageops::crop_imm(
        &image,
        (area.left() * ppp) as u32,
        (area.top() * ppp) as u32,
        (area.width() * ppp) as u32,
        (area.height() * ppp) as u32,
    )
    .to_image();
    let path = common::output_dir().join(format!("{name}-{}.png", variant.suffix()));
    crop.save(&path).expect("write snapshot");
    println!("wrote {}", path.display());
}

/// Selects `action` and brings its bar into view on the timeline. Returns
/// the middle of the bar on screen.
fn bar_of(harness: &mut egui_kittest::Harness<'_, Shell>, action: &str) -> egui::Pos2 {
    use moshionly_core::NodeId;
    let action = NodeId::from(action);
    let layer = {
        let node = harness.state().editor().document().get(&action).cloned();
        node.and_then(|node| node.target().cloned())
            .expect("an action on a layer")
    };
    harness.state_mut().inspector_mut().tab = InspectorTab::Animate;
    let editor = harness.state_mut().editor_mut();
    editor.selection.select(layer);
    editor.set_actions([action.clone()]);
    harness.run();
    let shell = harness.state();
    let artboard = shell.editor().artboard().unwrap().clone();
    let groups = moshionly_app::editor::timeline::timeline_groups(
        shell.editor().document(),
        &artboard,
        &Default::default(),
    );
    let shown = moshionly_app::timeline::rows(&groups);
    let (row, bar) = shown
        .iter()
        .enumerate()
        .find_map(|(index, row)| match *row {
            moshionly_app::timeline::Row::Bar(g, b) if groups[g].bars[b].key == action.as_str() => {
                Some((index, &groups[g].bars[b]))
            }
            _ => None,
        })
        .expect("the action has a bar");
    let layout = shell.timeline_layout().expect("the timeline was drawn");
    layout.bar_rect(row, bar.start, bar.end).center()
}

/// The Animate tab's easing section, with a curve copied: Paste easing is
/// ready next to Copy easing.
#[test]
fn easing_copy_and_paste_buttons() {
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut harness = interactive(size, variant);
        harness
            .state_mut()
            .editor_mut()
            .apply(
                "Bounce",
                &[moshionly_core::Edit::set(
                    "dotin",
                    "easing",
                    serde_json::json!({"type": "bounce", "intensity": 70}),
                )],
            )
            .expect("the easing is set");
        bar_of(&mut harness, "dotin");
        // Copied with its shortcut, then another action is chosen.
        let all = egui::Modifiers::COMMAND | egui::Modifiers::ALT | egui::Modifiers::SHIFT;
        harness.key_press_modifiers(all, egui::Key::C);
        harness.run();
        bar_of(&mut harness, "titlein");
        harness.hover_at(egui::pos2(size.x / 2.0, 120.0));
        harness.run();
        let copy = harness.get_by_label("Copy easing").rect();
        let paste = harness.get_by_label("Paste easing").rect();
        assert!(
            !harness
                .get_by_label("Paste easing")
                .accesskit_node()
                .is_disabled()
        );
        let right = paste.max.x + 16.0;
        let area = egui::Rect::from_min_max(
            egui::pos2(right - 320.0, copy.top() - 30.0),
            egui::pos2(right, copy.bottom() + 190.0),
        );
        save_area(&mut harness, "easing-copy-paste", variant, area);
    }
}

/// The right-click menu of a timeline bar, with actions copied.
#[test]
fn timeline_bar_menu_with_copy_and_paste() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut harness = interactive(size, variant);
        let at = bar_of(&mut harness, "cardfade");
        harness.event(egui::Event::Copy);
        harness.run();
        let at_dot = bar_of(&mut harness, "dotin");
        let _ = at;
        harness.hover_at(at_dot);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: at_dot,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        // The pointer rests away from the entries.
        harness.hover_at(egui::pos2(size.x / 2.0, 300.0));
        harness.run();
        let area = ["Copy actions", "Play one after another"]
            .into_iter()
            .flat_map(|label| harness.get_all_by_label(label))
            .map(|node| node.rect())
            .reduce(egui::Rect::union)
            .expect("the menu is open")
            .expand(24.0);
        save_area(&mut harness, "timeline-bar-menu", variant, area);
    }
}

/// The Actions panel's Edit commands, with the ones for actions and easing.
#[test]
fn actions_panel_edit_with_actions_and_easing() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut harness = interactive(size, variant);
        bar_of(&mut harness, "cardfade");
        harness.event(egui::Event::Copy);
        harness.run();
        open_actions(&mut harness);
        let panel = actions_rect(&harness);
        let edit = harness
            .get_all_by_label("Edit")
            .map(|node| node.rect())
            .find(|rect| panel.contains(rect.center()))
            .expect("the Edit category")
            .center();
        harness.hover_at(edit);
        harness.run();
        // The pointer moves off the entries, so that none is lit.
        harness.hover_at(egui::pos2(edit.x, panel.top() - 40.0));
        harness.run();
        let area = actions_area(&harness);
        save_area(&mut harness, "actions-panel-edit", variant, area);
    }
}

/// The Actions panel's Edit commands in the shortest window the editor
/// allows: the list is cut at the top of the room the panel has and scrolls.
#[test]
fn actions_panel_edit_in_a_short_window() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(960.0, 600.0);
    for variant in Variant::ALL {
        let mut harness = interactive(size, variant);
        open_actions(&mut harness);
        let panel = actions_rect(&harness);
        let edit = harness
            .get_all_by_label("Edit")
            .map(|node| node.rect())
            .find(|rect| panel.contains(rect.center()))
            .expect("the Edit category")
            .center();
        harness.hover_at(edit);
        harness.run();
        harness.hover_at(egui::pos2(edit.x, panel.top() - 8.0));
        harness.run();
        save_render(&mut harness, "actions-panel-edit-short-window", variant);
    }
}

/// The layer list's right-click menu on a layer that has actions, with
/// actions copied.
#[test]
fn layers_menu_with_copy_and_paste_actions() {
    use egui_kittest::kittest::Queryable as _;
    if !can_render() {
        return;
    }
    let size = vec2(1440.0, 900.0);
    for variant in Variant::ALL {
        let mut harness = interactive(size, variant);
        harness
            .state_mut()
            .editor_mut()
            .selection
            .select(moshionly_core::NodeId::from("card"));
        harness.run();
        let row = harness
            .get_all_by_label("Card")
            .map(|node| node.rect())
            .find(|rect| rect.center().x < 240.0)
            .expect("the card's row")
            .center();
        harness.hover_at(row);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: row,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run();
        harness.get_by_label("Copy actions").click();
        harness.run();
        // Opened again, with actions to paste.
        harness.hover_at(row);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: row,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.hover_at(egui::pos2(size.x / 2.0, 300.0));
        harness.run();
        let area = ["Duplicate", "Delete"]
            .into_iter()
            .filter_map(|label| {
                harness
                    .get_all_by_label(label)
                    .map(|node| node.rect())
                    .find(|rect| rect.center().x < 500.0)
            })
            .reduce(egui::Rect::union)
            .expect("the menu is open")
            .expand(24.0);
        save_area(&mut harness, "layers-menu-actions", variant, area);
    }
}
