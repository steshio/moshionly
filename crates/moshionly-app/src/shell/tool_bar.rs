//! The tool bar that floats over the bottom of the canvas: the tools, in
//! groups ([`ToolGroup`]), and after a hairline the Actions tile, which opens
//! the Actions panel. A group that offers more than one thing has a caret
//! beside its tile that opens a menu above the bar. The Actions tile is not a
//! tool: it is never the active tool and never turns blue.

use egui::{
    Align, Align2, Color32, Layout, Popup, PopupCloseBehavior, Rect, RectAlign, Sense, Stroke, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2,
};

use crate::{
    commands::{CommandId, CommandRegistry},
    theme::{Theme, icons},
    widgets::{MenuItem, ToolButton, menu_separator, paint, popup_frame, tooltip},
};

/// What a click or drag on the canvas does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tool {
    /// Select, move and resize layers.
    #[default]
    Select,
    /// Draw a scene. Its command is still called the artboard tool.
    Artboard,
    /// Draw a frame, inside the scene under the pointer, and inside the
    /// deepest frame there is under the pointer in it.
    Frame,
    /// Draw a rectangle.
    Rectangle,
    /// Draw an ellipse.
    Ellipse,
    /// Draw a straight line.
    Line,
    /// Draw a straight line with an arrowhead at its end.
    Arrow,
    /// Draw a star.
    Star,
    /// Draw a path.
    Pen,
    /// Place text.
    Text,
    /// Place an image.
    Image,
}

impl Tool {
    /// Every tool. Order here is the order commands are matched in, not the
    /// tool bar, which is [`ToolGroup::BAR`].
    pub const ALL: [Self; 11] = [
        Self::Select,
        Self::Artboard,
        Self::Frame,
        Self::Rectangle,
        Self::Ellipse,
        Self::Line,
        Self::Arrow,
        Self::Star,
        Self::Pen,
        Self::Text,
        Self::Image,
    ];

    /// The tools that share the scene tile, the scene first. The scene is
    /// the one shown until the frame is chosen.
    pub const SCENES: [Self; 2] = [Self::Artboard, Self::Frame];

    /// Primitive shapes that share the shapes tile, rectangle first. The
    /// rectangle is the shape shown until another one is chosen.
    pub const SHAPES: [Self; 5] = [
        Self::Rectangle,
        Self::Ellipse,
        Self::Line,
        Self::Arrow,
        Self::Star,
    ];

    /// Whether this tool draws a primitive shape.
    pub fn is_shape(self) -> bool {
        Self::SHAPES.contains(&self)
    }

    /// Whether this tool draws a scene or a frame, the two that share the
    /// scene tile.
    pub fn is_scene_or_frame(self) -> bool {
        Self::SCENES.contains(&self)
    }

    /// Whether this tool draws a straight line: a path of two anchors.
    pub fn is_line(self) -> bool {
        matches!(self, Self::Line | Self::Arrow)
    }

    /// The command that switches to this tool. It carries the tool's name,
    /// icon and shortcut.
    pub fn command(self) -> CommandId {
        match self {
            Self::Select => CommandId::ToolSelect,
            Self::Artboard => CommandId::ToolArtboard,
            Self::Frame => CommandId::ToolFrame,
            Self::Rectangle => CommandId::ToolRectangle,
            Self::Ellipse => CommandId::ToolEllipse,
            Self::Line => CommandId::ToolLine,
            Self::Arrow => CommandId::ToolArrow,
            Self::Star => CommandId::ToolStar,
            Self::Pen => CommandId::ToolPen,
            Self::Text => CommandId::ToolText,
            Self::Image => CommandId::ToolImage,
        }
    }

    /// The tool a command switches to, if it is a tool command.
    pub fn from_command(id: CommandId) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.command() == id)
    }
}

/// One tile of the tool bar: the tools it can show, and what else its menu
/// offers below a hairline. A group with more than one entry gets a caret
/// that opens its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolGroup {
    /// What the caret is called, in its tooltip and for screen readers.
    pub name: &'static str,
    /// The tools the tile can show, in menu order. The first shows until
    /// another is chosen.
    pub tools: &'static [Tool],
    /// The entries below the hairline, which bring in files. Choosing one
    /// opens a file chooser at once and leaves the tool as it was, so the
    /// tile never shows one of them as the active tool, the image tool's
    /// entry included.
    pub imports: &'static [CommandId],
}

impl ToolGroup {
    /// The shapes, then what brings in an image, and video and sound. The
    /// image tool asks for its file straight away, so it is an entry of the
    /// menu and never the tool the tile shows.
    pub const SHAPES: Self = Self {
        name: "Shapes",
        tools: &Tool::SHAPES,
        imports: &[CommandId::ToolImage, CommandId::ImportMedia],
    };

    /// The scene, then the frame that goes inside a scene. The tile shows
    /// the one chosen last.
    pub const SCENES: Self = Self {
        name: "Scene and frame",
        tools: &Tool::SCENES,
        imports: &[],
    };

    /// The tool bar, left to right.
    pub const BAR: [Self; 5] = [
        Self::single("Select", &[Tool::Select]),
        Self::SCENES,
        Self::SHAPES,
        Self::single("Pen", &[Tool::Pen]),
        Self::single("Text", &[Tool::Text]),
    ];

    const fn single(name: &'static str, tool: &'static [Tool; 1]) -> Self {
        Self {
            name,
            tools: tool,
            imports: &[],
        }
    }

    /// Every entry of the group's menu, in order.
    pub fn entries(&self) -> impl Iterator<Item = CommandId> + '_ {
        self.tools
            .iter()
            .map(|tool| tool.command())
            .chain(self.imports.iter().copied())
    }

    /// Whether the tile has a caret and a menu: only when there is more
    /// than one thing to choose.
    pub fn has_menu(&self) -> bool {
        self.entries().count() > 1
    }

    /// Whether `tool` is one of the group's tools, the ones that can be the
    /// active tool.
    pub fn holds(&self, tool: Tool) -> bool {
        self.tools.contains(&tool)
    }

    /// The tool the tile shows: `active` when it is one of the group's
    /// tools, otherwise `last`, the one chosen from it last, when it is one
    /// of them, and otherwise the first.
    pub fn shown(&self, active: Tool, last: Tool) -> Tool {
        if self.holds(active) {
            active
        } else if self.holds(last) {
            last
        } else {
            self.tools[0]
        }
    }

    /// The tool of the group that was chosen last, out of `last_chosen`, the
    /// tools chosen last from the groups of the bar: the first of them the
    /// group holds, or its first tool when it holds none.
    pub fn remembered(&self, last_chosen: &[Tool]) -> Tool {
        last_chosen
            .iter()
            .copied()
            .find(|tool| self.holds(*tool))
            .unwrap_or(self.tools[0])
    }

    /// Width of the group on the bar: the tile, and the caret beside it.
    fn width(&self, theme: &Theme) -> f32 {
        let caret = if self.has_menu() {
            CARET_GAP + CARET_WIDTH
        } else {
            0.0
        };
        theme.size.tool_button + caret
    }
}

/// Where a group's menu opens when there is no room above the bar for it:
/// under the bar, at the same left edge. The menu is tried above first, and
/// then here, and it goes to the first place that fits inside the window.
/// Nothing else is tried: egui's own list would go on to the sides of the
/// group, over the tiles next to it.
const MENU_BELOW_THE_BAR: RectAlign = RectAlign {
    parent: Align2::LEFT_BOTTOM,
    child: Align2::LEFT_TOP,
};

/// Width of the zone that holds a group's caret, right of its tile.
const CARET_WIDTH: f32 = 16.0;
/// Room between a tile and its caret, so their highlights read as two.
const CARET_GAP: f32 = 2.0;

/// Width of the hairline that sets the Actions tile apart from the tools.
const DIVIDER_WIDTH: f32 = 1.0;

/// The rectangle the tool bar occupies over `canvas`: centred, a little above
/// the bottom edge. Floating panels cover the canvas's edges, so the bar is
/// placed in the part they leave clear (see [`ShellLayout`](super::ShellLayout)).
pub fn tool_bar_rect(canvas: Rect, theme: &Theme) -> Rect {
    let size = &theme.size;
    let pad = (size.tool_bar - size.tool_button) / 2.0;
    let groups: f32 = ToolGroup::BAR.iter().map(|group| group.width(theme)).sum();
    // The gaps between the groups, and one each side of the hairline.
    let gaps = (ToolGroup::BAR.len() + 1) as f32 * theme.space.md;
    let actions = DIVIDER_WIDTH + size.tool_button;
    Rect::from_center_size(
        pos2(
            canvas.center().x.round(),
            canvas.bottom() - size.tool_bar_inset - size.tool_bar / 2.0,
        ),
        Vec2::new(pad + groups + gaps + actions + pad, size.tool_bar),
    )
}

/// Draws the tool bar over `canvas`, in the part of it that panels leave
/// `clear`, and returns the command of what was clicked, if anything: a
/// tool, an entry of a group's menu, or [`CommandId::Actions`] for the
/// Actions tile.
///
/// `last_chosen` holds the tools chosen last from the groups that have a
/// menu (the last shape, and the scene or the frame): a tile shows the one
/// of its group unless the active tool is one of the group's tools.
/// `actions_open` is whether the Actions panel is showing, which the Actions
/// tile shows as held down.
pub fn tool_bar(
    ui: &mut Ui,
    canvas: Rect,
    clear: Rect,
    active: Tool,
    last_chosen: &[Tool],
    actions_open: bool,
    commands: &CommandRegistry,
) -> Option<CommandId> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let size = &theme.size;
    let rect = tool_bar_rect(clear, theme);
    let mut clicked = None;

    let mut bar = ui.new_child(
        UiBuilder::new()
            .id_salt("tool-bar")
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    bar.set_clip_rect(canvas.intersect(ui.clip_rect()));
    // Swallow clicks between the buttons so they do not reach the canvas.
    bar.interact(
        rect,
        bar.scope_id().with("background"),
        Sense::click_and_drag(),
    );

    paint::shadows(bar.painter(), rect, theme.radius.lg, &theme.shadow.float);
    paint::panel(
        bar.painter(),
        rect,
        theme.radius.lg,
        c.raised,
        Stroke::new(1.0, c.border),
    );

    bar.spacing_mut().item_spacing.x = theme.space.md;
    bar.add_space((size.tool_bar - size.tool_button) / 2.0);
    for group in &ToolGroup::BAR {
        let last = group.remembered(last_chosen);
        if let Some(command) = group_tiles(&mut bar, group, active, last, commands) {
            clicked = Some(command);
        }
    }
    if actions_tile(&mut bar, actions_open) {
        clicked = Some(CommandId::Actions);
    }
    clicked
}

/// A hairline, then the Actions tile. Returns whether the tile was clicked.
///
/// The tile is no tool: its icon is the one of an inactive tool, and while
/// the panel it opens is open it is held down in the neutral pressed colour
/// instead of turning accent.
fn actions_tile(ui: &mut Ui, open: bool) -> bool {
    let theme = Theme::of(ui);
    let (divider, _) = ui.allocate_exact_size(
        Vec2::new(DIVIDER_WIDTH, theme.size.icon_large),
        Sense::hover(),
    );
    ui.painter().vline(
        divider.center().x,
        divider.y_range(),
        Stroke::new(1.0, theme.color.border_strong),
    );
    let name = CommandId::Actions.name();
    let shortcut = CommandId::Actions.shortcut_label().unwrap_or_default();
    ui.add(
        ToolButton::action(name, icons::paint_actions)
            .shortcut(&shortcut)
            .pressed(open),
    )
    .clicked()
}

/// One group: its tile and, when it has a menu, the caret that opens it.
fn group_tiles(
    ui: &mut Ui,
    group: &ToolGroup,
    active: Tool,
    last: Tool,
    commands: &CommandRegistry,
) -> Option<CommandId> {
    let theme = Theme::of(ui);
    let side = theme.size.tool_button;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(group.width(theme), side), Sense::hover());
    let shown = group.shown(active, last);
    let command = shown.command();
    let shortcut = command.shortcut_label().unwrap_or_default();
    let mut tile = ToolButton::new(command.icon().unwrap_or(icons::CURSOR), command.name())
        .selected(group.holds(active));
    if !shortcut.is_empty() {
        tile = tile.shortcut(&shortcut);
    }
    let tile = ui.place(Rect::from_min_size(rect.min, Vec2::splat(side)), tile);
    let mut picked = tile.clicked().then_some(command);
    if group.has_menu() {
        let caret = Rect::from_min_max(pos2(rect.right() - CARET_WIDTH, rect.top()), rect.max);
        // A choice from the menu wins over a click on the tile.
        picked = group_menu(ui, group, caret, rect, shown, commands).or(picked);
    }
    picked
}

/// The caret of `group` in `rect`, and the menu it opens above the group's
/// `whole` width, with a check on the tool the tile `shown`s.
fn group_menu(
    ui: &mut Ui,
    group: &ToolGroup,
    rect: Rect,
    whole: Rect,
    shown: Tool,
    commands: &CommandRegistry,
) -> Option<CommandId> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let caret = ui.interact(
        rect,
        ui.scope_id().with(("caret", group.name)),
        Sense::click(),
    );
    caret.widget_info(|| WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), group.name));
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&caret));
    if ui.is_rect_visible(rect) {
        let radius = theme.radius.sm + 1.0;
        let (fill, ink) = if caret.is_pointer_button_down_on() {
            (c.well_pressed, c.text)
        } else if open || caret.hovered() {
            (c.well_hover, c.text)
        } else {
            (Color32::TRANSPARENT, c.text_secondary)
        };
        ui.painter().rect_filled(rect, radius, fill);
        if caret.has_focus() {
            paint::focus_ring(ui.painter(), rect, radius, c.focus_ring);
        }
        icons::paint(ui.painter(), rect.center(), icons::CARET_DOWN, 10.0, ink);
    }

    let mut picked = None;
    let mut row = |ui: &mut Ui, id: CommandId| {
        let shortcut = id.shortcut_label().unwrap_or_default();
        let mut item =
            MenuItem::new(commands.label(id)).check_column(Tool::from_command(id) == Some(shown));
        if let Some(icon) = id.icon() {
            item = item.icon(icon);
        }
        if !shortcut.is_empty() {
            item = item.shortcut(&shortcut);
        }
        let response = ui.add_enabled(commands.is_enabled(id), item);
        let response = match commands.disabled_reason(id) {
            Some(reason) => response.on_disabled_hover_text(reason),
            None => response,
        };
        if response.clicked() {
            picked = Some(id);
        }
    };
    Popup::menu(&caret)
        .anchor(whole)
        .align(RectAlign {
            parent: Align2::LEFT_TOP,
            child: Align2::LEFT_BOTTOM,
        })
        .align_alternatives(&[MENU_BELOW_THE_BAR])
        .gap(theme.space.md)
        .width(theme.size.menu_width)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .frame(popup_frame(ui))
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
            for tool in group.tools {
                row(ui, tool.command());
            }
            if !group.imports.is_empty() {
                menu_separator(ui);
            }
            for id in group.imports {
                row(ui, *id);
            }
        });
    tooltip(caret, group.name, None);
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::layout::{CANVAS_MIN, FLOATING_CLEAR_MIN_WIDTH, PANEL_GAP};

    #[test]
    fn the_bar_fits_the_narrowest_canvas_of_both_layouts() {
        // Docked, the canvas can be dragged down to its least width; floating,
        // the panels cover the canvas's edges, so the bar must fit in the
        // least clear width between them.
        for least in [CANVAS_MIN.x, FLOATING_CLEAR_MIN_WIDTH] {
            for theme in [Theme::light(), Theme::dark()] {
                let clear = Rect::from_min_size(pos2(100.0, 50.0), Vec2::new(least, 400.0));
                let bar = tool_bar_rect(clear, theme);
                assert!(
                    bar.left() >= clear.left() && bar.right() <= clear.right(),
                    "the bar ({} wide) is wider than {least}",
                    bar.width()
                );
                // With a little air on each side.
                assert!(clear.width() - bar.width() >= PANEL_GAP * 2.0, "{least}");
            }
        }
    }

    #[test]
    fn the_bar_is_sized_from_its_groups() {
        let theme = Theme::light();
        let bar = tool_bar_rect(
            Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(900.0)),
            theme,
        );
        assert_eq!(bar.height(), 48.0);
        // Padding 8, five tiles of 32, two carets (the scene tile's and the
        // shapes tile's) of 16 each two away from its tile, 8 between the
        // groups, then a hairline of 1 with 8 either side of it and the
        // Actions tile of 32.
        assert_eq!(
            bar.width(),
            8.0 + 5.0 * 32.0 + 2.0 * (2.0 + 16.0) + 4.0 * 8.0 + 2.0 * 8.0 + 1.0 + 32.0 + 8.0
        );
    }

    #[test]
    fn every_tool_has_a_command_with_an_icon_and_a_shortcut() {
        for tool in Tool::ALL {
            let command = tool.command();
            assert_eq!(Tool::from_command(command), Some(tool));
            assert!(command.icon().is_some(), "{tool:?}");
            // L is still loop playback; the line tool has no key until the
            // shortcuts are settled together.
            assert!(
                command.shortcut().is_some() || tool == Tool::Line,
                "{tool:?}"
            );
        }
        assert_eq!(Tool::from_command(CommandId::Undo), None);
        assert_eq!(Tool::from_command(CommandId::AskAi), None);
    }

    #[test]
    fn the_groups_are_tools_only_in_order() {
        let tiles: Vec<Tool> = ToolGroup::BAR.iter().map(|group| group.tools[0]).collect();
        assert_eq!(
            tiles,
            [
                Tool::Select,
                Tool::Artboard,
                Tool::Rectangle,
                Tool::Pen,
                Tool::Text
            ]
        );
        let names: Vec<&str> = ToolGroup::BAR.iter().map(|group| group.name).collect();
        assert_eq!(
            names,
            ["Select", "Scene and frame", "Shapes", "Pen", "Text"]
        );
        // No Ask AI, and the image tool is in the shapes menu, not a tile.
        for group in &ToolGroup::BAR {
            assert!(!group.entries().any(|id| id == CommandId::AskAi));
            assert!(!group.tools.contains(&Tool::Image), "{}", group.name);
        }
    }

    #[test]
    fn only_a_group_with_more_than_one_entry_has_a_caret() {
        let with_menu: Vec<&str> = ToolGroup::BAR
            .iter()
            .filter(|group| group.has_menu())
            .map(|group| group.name)
            .collect();
        assert_eq!(with_menu, ["Scene and frame", "Shapes"]);
        let one_import = ToolGroup {
            name: "Pen",
            tools: &[Tool::Pen],
            imports: &[CommandId::ImportImage],
        };
        assert!(one_import.has_menu());
    }

    #[test]
    fn the_shapes_menu_lists_the_shapes_then_what_brings_files_in() {
        let entries: Vec<CommandId> = ToolGroup::SHAPES.entries().collect();
        assert_eq!(
            entries,
            [
                CommandId::ToolRectangle,
                CommandId::ToolEllipse,
                CommandId::ToolLine,
                CommandId::ToolArrow,
                CommandId::ToolStar,
                CommandId::ToolImage,
                CommandId::ImportMedia,
            ]
        );
        for id in entries {
            assert!(id.icon().is_some(), "{id:?}");
            assert!(
                id.shortcut().is_some() || id == CommandId::ToolLine,
                "{id:?}"
            );
        }
    }

    #[test]
    fn the_scene_menu_lists_the_scene_then_the_frame() {
        let entries: Vec<CommandId> = ToolGroup::SCENES.entries().collect();
        assert_eq!(entries, [CommandId::ToolArtboard, CommandId::ToolFrame]);
        assert_eq!(CommandId::ToolArtboard.name(), "Scene");
        assert_eq!(CommandId::ToolFrame.name(), "Frame");
        // The scene keeps its key, and the frame has its own.
        assert_eq!(
            CommandId::ToolArtboard.shortcut_label().as_deref(),
            Some("A")
        );
        assert_eq!(CommandId::ToolFrame.shortcut_label().as_deref(), Some("F"));
        assert!(Tool::Artboard.is_scene_or_frame() && Tool::Frame.is_scene_or_frame());
        assert!(!Tool::Rectangle.is_scene_or_frame());
    }

    #[test]
    fn the_scene_tile_shows_the_one_chosen_last() {
        let scenes = ToolGroup::SCENES;
        // Until the frame is chosen the tile shows the scene.
        assert_eq!(scenes.shown(Tool::Select, Tool::Artboard), Tool::Artboard);
        assert_eq!(scenes.shown(Tool::Frame, Tool::Artboard), Tool::Frame);
        // Leaving the frame tool keeps the frame on the tile.
        assert_eq!(scenes.shown(Tool::Select, Tool::Frame), Tool::Frame);
        assert_eq!(scenes.shown(Tool::Rectangle, Tool::Frame), Tool::Frame);
        // Each group takes its own remembered tool out of the list.
        let last = [Tool::Star, Tool::Frame];
        assert_eq!(ToolGroup::SHAPES.remembered(&last), Tool::Star);
        assert_eq!(scenes.remembered(&last), Tool::Frame);
        assert_eq!(ToolGroup::BAR[0].remembered(&last), Tool::Select);
        assert_eq!(scenes.remembered(&[]), Tool::Artboard);
    }

    #[test]
    fn the_shapes_tile_shows_the_last_shape() {
        let shapes = ToolGroup::SHAPES;
        assert_eq!(shapes.shown(Tool::Select, Tool::Rectangle), Tool::Rectangle);
        // Choosing a shape, from the menu or its key, is what the tile shows.
        assert_eq!(shapes.shown(Tool::Ellipse, Tool::Ellipse), Tool::Ellipse);
        // Leaving the shape tool keeps that shape on the tile.
        assert_eq!(shapes.shown(Tool::Select, Tool::Star), Tool::Star);
        assert_eq!(shapes.shown(Tool::Pen, Tool::Star), Tool::Star);
        // A remembered tool that is not a shape falls back to the first.
        assert_eq!(shapes.shown(Tool::Text, Tool::Select), Tool::Rectangle);
        // The image tool is a menu entry that opens a chooser: it is never
        // the active tool, so it is not what the tile shows or selects.
        assert!(!shapes.holds(Tool::Image));
        assert!(shapes.entries().any(|id| id == CommandId::ToolImage));
        // A group of one always shows its tool.
        let pen = ToolGroup::BAR[3];
        assert_eq!(pen.shown(Tool::Select, Tool::Star), Tool::Pen);
        assert!(pen.holds(Tool::Pen) && !pen.holds(Tool::Rectangle));
    }

    #[test]
    fn the_bar_sits_centred_above_the_bottom_of_the_canvas() {
        let theme = Theme::light();
        let canvas = Rect::from_min_max(pos2(248.0, 44.0), pos2(1176.0, 652.0));
        let bar = tool_bar_rect(canvas, theme);
        assert_eq!(bar.center().x, canvas.center().x);
        assert_eq!(bar.bottom(), canvas.bottom() - theme.size.tool_bar_inset);
        assert_eq!(bar.height(), theme.size.tool_bar);
        assert!(bar.width() < canvas.width());
    }
}
