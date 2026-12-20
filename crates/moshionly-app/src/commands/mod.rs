//! Commands: everything the user can ask the editor to do.
//!
//! A command has a name, a category, an optional icon and an optional keyboard
//! shortcut ([`CommandId`]). Menus, buttons, shortcuts and the Actions panel
//! all refer to commands by id, so each one is described in exactly one place.
//! [`CommandRegistry`] holds what changes while the app runs: which commands
//! are currently enabled. It also turns key presses into commands, and finds
//! the commands that match what was typed into the Actions panel
//! ([`CommandRegistry::search`]).
//!
//! The registry only *names* what should happen. Carrying a command out is the
//! job of whoever owns the state it touches.

mod shortcut;

use std::collections::{HashMap, HashSet};

use egui::{Context, Event, Key, KeyboardShortcut, Modifiers};

pub use shortcut::shortcut_text;

use crate::theme::icons;

/// The menu a command is listed under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    /// Projects and files.
    File,
    /// Changing the selection.
    Edit,
    /// Lining the selected layers up and spacing them out.
    Arrange,
    /// What the window shows.
    View,
    /// Playing the animation.
    Playback,
    /// The tools of the tool bar.
    Tools,
    /// Finding out how to use the app.
    Help,
}

impl Category {
    /// Every category, in menu order.
    pub const ALL: [Self; 7] = [
        Self::File,
        Self::Edit,
        Self::Arrange,
        Self::View,
        Self::Playback,
        Self::Tools,
        Self::Help,
    ];

    /// The name shown as a menu heading.
    pub fn label(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Edit => "Edit",
            Self::Arrange => "Arrange",
            Self::View => "View",
            Self::Playback => "Playback",
            Self::Tools => "Tools",
            Self::Help => "Help",
        }
    }
}

const fn key(logical_key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::NONE, logical_key))
}

const fn cmd(logical_key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::COMMAND, logical_key))
}

const fn alt(logical_key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::ALT, logical_key))
}

const fn shift(logical_key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::SHIFT, logical_key))
}

const fn cmd_alt(logical_key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(
        Modifiers::COMMAND.plus(Modifiers::ALT),
        logical_key,
    ))
}

const fn cmd_alt_shift(logical_key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(
        Modifiers::COMMAND
            .plus(Modifiers::ALT)
            .plus(Modifiers::SHIFT),
        logical_key,
    ))
}

/// Control and Option (⌃⌥) on a Mac, Ctrl and Alt elsewhere, where the
/// command key is Ctrl.
const fn ctrl_alt(logical_key: Key) -> Option<KeyboardShortcut> {
    let control = if cfg!(target_os = "macos") {
        Modifiers::CTRL
    } else {
        Modifiers::COMMAND
    };
    Some(KeyboardShortcut::new(
        control.plus(Modifiers::ALT),
        logical_key,
    ))
}

/// Control and Command (⌃⌘) on a Mac, Ctrl and Alt elsewhere, where the
/// command key is Ctrl.
const fn ctrl_cmd(logical_key: Key) -> Option<KeyboardShortcut> {
    let modifiers = if cfg!(target_os = "macos") {
        Modifiers::CTRL.plus(Modifiers::COMMAND)
    } else {
        Modifiers::COMMAND.plus(Modifiers::ALT)
    };
    Some(KeyboardShortcut::new(modifiers, logical_key))
}

/// Control and Shift (⌃⇧) on a Mac, Ctrl and Shift elsewhere, where the
/// command key is Ctrl.
const fn ctrl_shift(logical_key: Key) -> Option<KeyboardShortcut> {
    let control = if cfg!(target_os = "macos") {
        Modifiers::CTRL
    } else {
        Modifiers::COMMAND
    };
    Some(KeyboardShortcut::new(
        control.plus(Modifiers::SHIFT),
        logical_key,
    ))
}

const fn cmd_shift(logical_key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(
        Modifiers::COMMAND.plus(Modifiers::SHIFT),
        logical_key,
    ))
}

/// Declares the command table: the [`CommandId`] enum and, for every command,
/// its category, name, icon and shortcut.
macro_rules! commands {
    ($( $id:ident: $category:ident, $name:literal, $icon:expr, $shortcut:expr; )*) => {
        /// Names one command.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum CommandId {
            $( #[doc = $name] $id, )*
        }

        impl CommandId {
            /// Every command, in menu order.
            pub const ALL: &'static [Self] = &[ $( Self::$id, )* ];

            /// The name shown in menus and in the Actions panel.
            pub fn name(self) -> &'static str {
                match self { $( Self::$id => $name, )* }
            }

            /// The menu the command is listed under.
            pub fn category(self) -> Category {
                match self { $( Self::$id => Category::$category, )* }
            }

            /// The command's icon, if it has one.
            pub fn icon(self) -> Option<&'static str> {
                match self { $( Self::$id => $icon, )* }
            }

            /// The command's keyboard shortcut, if it has one.
            pub fn shortcut(self) -> Option<KeyboardShortcut> {
                match self { $( Self::$id => $shortcut, )* }
            }
        }
    };
}

commands! {
    NewProject: File, "New project", Some(icons::FILE_PLUS), cmd(Key::N);
    OpenProject: File, "Open…", Some(icons::FOLDER_OPEN), cmd(Key::O);
    // No shortcut: none is free and usual on every system.
    GoHome: File, "All projects", Some(icons::GRID_FOUR), None;
    Save: File, "Save", Some(icons::FLOPPY_DISK), cmd(Key::S);
    SaveAs: File, "Save as…", None, cmd_shift(Key::S);
    // Its name in menus says what choosing it does now: "Turn autosave off".
    ToggleAutosave: File, "Autosave", Some(icons::CLOCK), None;
    // Asks again about work kept after a crash, once the question was closed.
    RecoverUnsaved: File, "Recover unsaved changes…", Some(icons::ARROW_COUNTER_CLOCKWISE), None;
    RenameProject: File, "Rename…", Some(icons::PENCIL_SIMPLE), None;
    ImportImage: File, "Import image or SVG…", Some(icons::IMAGE), cmd_shift(Key::I);
    ImportMedia: File, "Import video or sound…", Some(icons::FILM_STRIP), cmd_alt(Key::I);
    Export: File, "Export…", Some(icons::EXPORT), cmd(Key::E);

    Undo: Edit, "Undo", Some(icons::ARROW_U_UP_LEFT), cmd(Key::Z);
    Redo: Edit, "Redo", Some(icons::ARROW_U_UP_RIGHT), cmd_shift(Key::Z);
    Cut: Edit, "Cut", None, cmd(Key::X);
    Copy: Edit, "Copy", Some(icons::COPY), cmd(Key::C);
    Paste: Edit, "Paste", None, cmd(Key::V);
    // Paste here has no shortcut yet.
    PasteHere: Edit, "Paste here", None, None;
    // Copy and Paste take selected actions too; these two always mean actions.
    CopyActions: Edit, "Copy actions", None, None;
    PasteActions: Edit, "Paste actions", None, None;
    // ⇧⌘C is kept for copying a picture of the selection.
    CopyEasing: Edit, "Copy easing", None, cmd_alt_shift(Key::C);
    PasteEasing: Edit, "Paste easing", None, cmd_alt_shift(Key::V);
    Duplicate: Edit, "Duplicate", None, cmd(Key::D);
    Delete: Edit, "Delete", Some(icons::TRASH), key(Key::Backspace);
    SelectAll: Edit, "Select all", Some(icons::SELECTION_ALL), cmd(Key::A);
    Deselect: Edit, "Deselect", None, key(Key::Escape);
    Group: Edit, "Group selection", Some(icons::FOLDER_SIMPLE), cmd(Key::G);
    Ungroup: Edit, "Ungroup", None, cmd_shift(Key::G);
    // As in Figma. The frame it makes does not clip: Clip content turns that on.
    FrameSelection: Edit, "Frame selection", Some(icons::HASH), cmd_alt(Key::G);
    FrameToGroup: Edit, "Frame to group", Some(icons::FOLDER_SIMPLE), None;
    UseAsMask: Edit, "Use as mask", Some(icons::MASK_HAPPY), ctrl_cmd(Key::M);
    RemoveMask: Edit, "Remove mask", None, None;
    BringToFront: Edit, "Bring to front", Some(icons::STACK), cmd_alt(Key::CloseBracket);
    BringForward: Edit, "Bring forward", None, cmd(Key::CloseBracket);
    SendBackward: Edit, "Send backward", None, cmd(Key::OpenBracket);
    SendToBack: Edit, "Send to back", Some(icons::STACK_SIMPLE), cmd_alt(Key::OpenBracket);
    ToggleHidden: Edit, "Show or hide layer", Some(icons::EYE), cmd_shift(Key::H);
    ToggleLocked: Edit, "Lock or unlock layer", Some(icons::LOCK_SIMPLE), cmd_shift(Key::L);
    RenameLayer: Edit, "Rename layer", Some(icons::PENCIL_SIMPLE), cmd(Key::R);
    CreateComponent: Edit, "Create component", Some(icons::DIAMONDS_FOUR), cmd_alt(Key::K);
    InsertInstance: Edit, "Insert instance", Some(icons::DIAMOND), None;
    GoToMainComponent: Edit, "Go to main component", Some(icons::ARROW_SQUARE_OUT), None;
    DetachInstance: Edit, "Detach instance", Some(icons::LINK_SIMPLE_BREAK), cmd_alt(Key::B);
    // On a copy, takes off what it changes in its main's layers; inside a copy, off the selected layers.
    ResetChanges: Edit, "Reset changes", Some(icons::ARROW_COUNTER_CLOCKWISE), None;
    // Enter, as Escape is Deselect: on the one selected path it goes in to the
    // points, and Enter or Escape comes out. Its name says which it does now.
    EditPoints: Edit, "Edit points", Some(icons::BEZIER_CURVE), key(Key::Enter);
    // A rectangle, ellipse, star or text becomes a path, to edit its points.
    // No shortcut: the shortcuts are settled together.
    ConvertToPath: Edit, "Convert to path", Some(icons::PATH), None;
    // Only while points are edited.
    ClosePath: Edit, "Close path", None, None;
    OpenPath: Edit, "Open path", None, None;
    // Enabled only while the project uses fonts this computer lacks.
    ReplaceFonts: Edit, "Replace fonts…", Some(icons::TEXT_AA), None;
    // The number keys, as in Figma: 1 to 9 are 10% to 90% and 0 is 100%. Two
    // keys pressed quickly one after the other make the two digits: 1 then 5
    // is 15%, 0 then 5 is 5% (see `CommandId::opacity_digit`).
    Opacity10: Edit, "Set opacity to 10%", None, key(Key::Num1);
    Opacity20: Edit, "Set opacity to 20%", None, key(Key::Num2);
    Opacity30: Edit, "Set opacity to 30%", None, key(Key::Num3);
    Opacity40: Edit, "Set opacity to 40%", None, key(Key::Num4);
    Opacity50: Edit, "Set opacity to 50%", None, key(Key::Num5);
    Opacity60: Edit, "Set opacity to 60%", None, key(Key::Num6);
    Opacity70: Edit, "Set opacity to 70%", None, key(Key::Num7);
    Opacity80: Edit, "Set opacity to 80%", None, key(Key::Num8);
    Opacity90: Edit, "Set opacity to 90%", None, key(Key::Num9);
    Opacity100: Edit, "Set opacity to 100%", None, key(Key::Num0);

    AlignLeft: Arrange, "Align left", Some(icons::ALIGN_LEFT), alt(Key::A);
    AlignHorizontalCenter: Arrange, "Align horizontal center", Some(icons::ALIGN_CENTER_HORIZONTAL), alt(Key::H);
    AlignRight: Arrange, "Align right", Some(icons::ALIGN_RIGHT), alt(Key::D);
    AlignTop: Arrange, "Align top", Some(icons::ALIGN_TOP), alt(Key::W);
    AlignVerticalCenter: Arrange, "Align vertical center", Some(icons::ALIGN_CENTER_VERTICAL), alt(Key::V);
    AlignBottom: Arrange, "Align bottom", Some(icons::ALIGN_BOTTOM), alt(Key::S);
    DistributeHorizontal: Arrange, "Distribute horizontal spacing", Some(icons::ARROWS_HORIZONTAL), ctrl_alt(Key::H);
    DistributeVertical: Arrange, "Distribute vertical spacing", Some(icons::ARROWS_VERTICAL), ctrl_alt(Key::V);
    TidyUp: Arrange, "Tidy up", Some(icons::GRID_FOUR), ctrl_alt(Key::T);

    ZoomIn: View, "Zoom in", Some(icons::MAGNIFYING_GLASS_PLUS), cmd(Key::Plus);
    ZoomOut: View, "Zoom out", Some(icons::MAGNIFYING_GLASS_MINUS), cmd(Key::Minus);
    ZoomToFit: View, "Zoom to fit", Some(icons::ARROWS_IN_SIMPLE), shift(Key::Num1);
    // ⇧0 as in Figma; ⌘0, which this had before, is an alternate.
    ZoomTo100: View, "Zoom to 100%", None, shift(Key::Num0);
    ShowRulers: View, "Show rulers", Some(icons::RULER), shift(Key::R);
    ShowGuides: View, "Show guides", None, cmd(Key::Semicolon);
    LockGuides: View, "Lock guides", Some(icons::LOCK_SIMPLE), None;
    ClearGuides: View, "Clear guides", None, None;
    ToggleChat: View, "Show or hide Vibe chat", Some(icons::CHAT_TEARDROP_TEXT), cmd(Key::J);
    ThemeSystem: View, "Theme: follow the system", Some(icons::CIRCLE_HALF), None;
    ThemeLight: View, "Theme: light", Some(icons::SUN), None;
    ThemeDark: View, "Theme: dark", Some(icons::MOON), None;
    LayoutDocked: View, "Layout: docked panels", Some(icons::SQUARES_FOUR), None;
    LayoutFloating: View, "Layout: floating panels", Some(icons::LAYOUT), None;
    // ⌘P as in Figma; ⌘K, which people know from it too, is an alternate.
    Actions: View, "Actions", Some(icons::COMMAND), cmd(Key::P);
    // Hides the panels, the timeline and the tool bar; the canvas and the top
    // bar stay. Its name says which it does now: "Hide interface".
    ToggleInterface: View, "Show or hide interface", Some(icons::SIDEBAR_SIMPLE), cmd(Key::Backslash);
    SwitchMode: View, "Switch between Design and Animate", Some(icons::SWAP), key(Key::M);

    PlayPause: Playback, "Play or pause", Some(icons::PLAY), key(Key::Space);
    JumpToStart: Playback, "Jump to start", Some(icons::SKIP_BACK), key(Key::Home);
    JumpToEnd: Playback, "Jump to end", Some(icons::SKIP_FORWARD), key(Key::End);
    PreviousFrame: Playback, "Previous frame", Some(icons::CARET_LEFT), key(Key::Comma);
    NextFrame: Playback, "Next frame", Some(icons::CARET_RIGHT), key(Key::Period);
    BackTenFrames: Playback, "Back ten frames", Some(icons::CARET_DOUBLE_LEFT), shift(Key::Comma);
    AheadTenFrames: Playback, "Ahead ten frames", Some(icons::CARET_DOUBLE_RIGHT), shift(Key::Period);
    // L is the Line tool, as in Figma, so loop has a key of its own.
    ToggleLoop: Playback, "Loop playback", Some(icons::REPEAT), alt(Key::L);

    ToolSelect: Tools, "Select", Some(icons::CURSOR), key(Key::V);
    // S is the Scene tool here and Slice in Figma, on purpose: scenes are what
    // this app is drawn on (see `CommandId::figma_difference`).
    ToolArtboard: Tools, "Scene", Some(icons::FRAME_CORNERS), key(Key::S);
    ToolFrame: Tools, "Frame", Some(icons::HASH), key(Key::F);
    ToolRectangle: Tools, "Rectangle", Some(icons::RECTANGLE), key(Key::R);
    ToolEllipse: Tools, "Ellipse", Some(icons::CIRCLE), key(Key::O);
    // Shift and L is the arrow, as in Figma.
    ToolLine: Tools, "Line", Some(icons::LINE_SEGMENT), key(Key::L);
    ToolArrow: Tools, "Arrow", Some(icons::ARROW_UP_RIGHT), shift(Key::L);
    // No key, as in Figma: S is the Scene tool.
    ToolStar: Tools, "Star", Some(icons::STAR), None;
    ToolPen: Tools, "Pen", Some(icons::PEN_NIB), key(Key::P);
    ToolText: Tools, "Text", Some(icons::TEXT_T), key(Key::T);
    // I is for the eyedropper, which does not exist yet.
    ToolImage: Tools, "Image", Some(icons::IMAGE), cmd_shift(Key::K);
    AskAi: Tools, "Ask AI", Some(icons::SPARKLE), None;
    ConnectAgent: Tools, "Connect an agent…", Some(icons::ROBOT), None;

    // ⌃⇧? as in Figma: every command with its key, searchable.
    ShowShortcuts: Help, "Keyboard shortcuts", Some(icons::KEYBOARD), ctrl_shift(Key::Questionmark);
}

impl CommandId {
    /// Other key presses that run the same command, besides
    /// [`shortcut`](Self::shortcut). They are not shown in menus.
    pub fn alternate_shortcuts(self) -> &'static [KeyboardShortcut] {
        const ZOOM_IN: &[KeyboardShortcut] =
            &[KeyboardShortcut::new(Modifiers::COMMAND, Key::Equals)];
        const DELETE: &[KeyboardShortcut] = &[KeyboardShortcut::new(Modifiers::NONE, Key::Delete)];
        // The Actions panel is ⌘P; ⌘K opens it too and is not shown.
        const ACTIONS: &[KeyboardShortcut] = &[KeyboardShortcut::new(Modifiers::COMMAND, Key::K)];
        // Shift+1 types "!" on a US layout, so egui reports Exclamationmark.
        const ZOOM_FIT: &[KeyboardShortcut] = &[KeyboardShortcut::new(
            Modifiers::SHIFT,
            Key::Exclamationmark,
        )];
        // ⌘0 was Zoom to 100% before ⇧0 was, and is not shown.
        const ZOOM_100: &[KeyboardShortcut] =
            &[KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0)];
        // "?" is Shift and "/" on a US layout, and egui reports whichever the
        // system says the key was.
        const SHORTCUTS: &[KeyboardShortcut] = &[KeyboardShortcut::new(
            if cfg!(target_os = "macos") {
                Modifiers::CTRL.plus(Modifiers::SHIFT)
            } else {
                Modifiers::COMMAND.plus(Modifiers::SHIFT)
            },
            Key::Slash,
        )];
        match self {
            // On most layouts "+" is Shift and "=", so accept the bare key too.
            Self::ZoomIn => ZOOM_IN,
            Self::ShowShortcuts => SHORTCUTS,
            Self::ZoomTo100 => ZOOM_100,
            Self::ZoomToFit => ZOOM_FIT,
            Self::Delete => DELETE,
            Self::Actions => ACTIONS,
            _ => &[],
        }
    }

    /// For the ten opacity commands, the number key that runs it: 1 to 9,
    /// and 0 for 100%. `None` for every other command.
    pub fn opacity_digit(self) -> Option<u8> {
        Some(match self {
            Self::Opacity10 => 1,
            Self::Opacity20 => 2,
            Self::Opacity30 => 3,
            Self::Opacity40 => 4,
            Self::Opacity50 => 5,
            Self::Opacity60 => 6,
            Self::Opacity70 => 7,
            Self::Opacity80 => 8,
            Self::Opacity90 => 9,
            Self::Opacity100 => 0,
            _ => return None,
        })
    }

    /// What is not the same as in Figma about this command's key, in a
    /// sentence for the list of shortcuts, or `None` when Figma has the same
    /// key for it, or has nothing like it. Only the differences that are on
    /// purpose are listed.
    pub fn figma_difference(self) -> Option<&'static str> {
        match self {
            Self::ToolArtboard => {
                Some("S picks the Scene tool here, on purpose. In Figma it picks the Slice tool.")
            }
            Self::SwitchMode => {
                Some("Figma does not use M. Here it switches between Design and Animate.")
            }
            Self::ToggleLoop => Some(
                "Figma has no loop playback, and L is the Line tool in both, so loop has a key of its own.",
            ),
            _ => None,
        }
    }

    /// The shortcut as text for menus and tooltips, for example `⇧⌘Z`.
    pub fn shortcut_label(self) -> Option<String> {
        self.shortcut()
            .map(|shortcut| shortcut_text(&shortcut, cfg!(target_os = "macos")))
    }
}

/// Who the keyboard belongs to: the editor, or something being typed into.
///
/// This is the one rule for every place that reacts to keys (shortcuts,
/// the arrow keys that nudge, Space that pans the canvas, the pen's Enter):
/// ask [`Keyboard::of`] at the moment the keys are read, and leave them
/// alone unless it says [`Editor`](Self::Editor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// The editor: every shortcut works.
    Editor,
    /// A text or number field being typed into, or the Actions panel:
    /// keys type there. Of the shortcuts only the app's own commands work,
    /// those with ⌘ (Ctrl elsewhere) outside the Edit and Arrange menus,
    /// such as Save and Actions (⌘P, which closes the panel again). ⌘Z, ⌘C
    /// and the like belong to the text.
    Typing,
}

impl Keyboard {
    /// Who has the keyboard right now: a field that has the keyboard
    /// focus, or the Actions panel while it is open (`actions_open`), from
    /// the frame it opens on.
    pub fn of(ctx: &Context, actions_open: bool) -> Self {
        if actions_open || ctx.text_edit_focused() {
            Self::Typing
        } else {
            Self::Editor
        }
    }

    /// Whether the editor has the keyboard.
    pub fn is_editor(self) -> bool {
        self == Self::Editor
    }

    /// Whether `shortcut`, which runs `id`, may run.
    pub fn allows(self, id: CommandId, shortcut: &KeyboardShortcut) -> bool {
        match self {
            Self::Editor => true,
            // Shift alone types: "<" is Shift and the comma key. The Arrange
            // commands are about the selection, as the Edit ones are, and
            // Ctrl and Alt together can be AltGr, which types.
            Self::Typing => {
                shortcut.modifiers.command
                    && !matches!(id.category(), Category::Edit | Category::Arrange)
            }
        }
    }
}

/// Which commands are enabled, and the translation of key presses into
/// commands.
#[derive(Clone, Debug, Default)]
pub struct CommandRegistry {
    disabled: HashSet<CommandId>,
    /// Why disabled commands cannot run, for their tooltips.
    reasons: HashMap<CommandId, String>,
    /// Names that say more than the fixed one right now: "Undo Move".
    labels: HashMap<CommandId, String>,
    /// What an enabled command says when the pointer rests on it.
    hints: HashMap<CommandId, String>,
    /// The text of the last paste event, which the platform hands over
    /// with ⌘V.
    pasted: Option<String>,
    /// Space is down and something else has already used it (see
    /// [`triggered`](Self::triggered)).
    space_spent: bool,
}

impl CommandRegistry {
    /// A registry with every command enabled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `id` can run right now. Disabled commands are greyed out in
    /// menus and ignored by shortcuts.
    pub fn is_enabled(&self, id: CommandId) -> bool {
        !self.disabled.contains(&id)
    }

    /// Enables or disables a command.
    pub fn set_enabled(&mut self, id: CommandId, enabled: bool) {
        if enabled {
            self.disabled.remove(&id);
        } else {
            self.disabled.insert(id);
        }
    }

    /// Says why `id` is disabled, shown when the pointer rests on it, or
    /// says nothing with `None`.
    pub fn set_disabled_reason(&mut self, id: CommandId, reason: Option<String>) {
        match reason {
            Some(reason) => {
                self.reasons.insert(id, reason);
            }
            None => {
                self.reasons.remove(&id);
            }
        }
    }

    /// Why `id` cannot run, when it is disabled and the reason is known.
    pub fn disabled_reason(&self, id: CommandId) -> Option<&str> {
        (!self.is_enabled(id))
            .then(|| self.reasons.get(&id).map(String::as_str))
            .flatten()
    }

    /// The name to show for `id` right now: the label set with
    /// [`set_label`](Self::set_label), or the command's own name.
    pub fn label(&self, id: CommandId) -> &str {
        self.labels.get(&id).map_or(id.name(), String::as_str)
    }

    /// Gives a command a name that says more for now, such as "Undo Move",
    /// or goes back to its own name with `None`.
    pub fn set_label(&mut self, id: CommandId, label: Option<String>) {
        match label {
            Some(label) => {
                self.labels.insert(id, label);
            }
            None => {
                self.labels.remove(&id);
            }
        }
    }

    /// What to say about `id` when the pointer rests on its line while it
    /// can run, or `None` for nothing. Set with
    /// [`set_hint`](Self::set_hint).
    pub fn hint(&self, id: CommandId) -> Option<&str> {
        self.hints.get(&id).map(String::as_str)
    }

    /// Gives an enabled command a line of explanation for its tooltip,
    /// such as what it does in the Animate tab, or takes it away with
    /// `None`. A disabled command says why it cannot run instead (see
    /// [`set_disabled_reason`](Self::set_disabled_reason)).
    pub fn set_hint(&mut self, id: CommandId, hint: Option<String>) {
        match hint {
            Some(hint) => {
                self.hints.insert(id, hint);
            }
            None => {
                self.hints.remove(&id);
            }
        }
    }

    /// The text of the most recent paste event, taken once. The platform
    /// sends the clipboard's text with ⌘V; a paste chosen from a menu has
    /// none and must read the clipboard itself.
    pub fn take_pasted(&mut self) -> Option<String> {
        self.pasted.take()
    }

    /// The commands whose shortcuts were pressed this frame, in the order
    /// they should run. Each key press is consumed, so nothing else reacts to
    /// it.
    ///
    /// Four rules keep shortcuts out of the way:
    ///
    /// - While something is being typed into (`keyboard`), only the app's
    ///   own commands are honoured (see [`Keyboard::allows`]). `V` and `<`
    ///   type characters, and the Edit commands (undo, copy, select all)
    ///   belong to the text; ⌘S still saves.
    /// - A shortcut with more modifiers wins over one with fewer, so ⇧⌘Z is
    ///   redo and never undo, and ⌥⌘K is never ⌘K.
    /// - The keys pressed with the shortcut that opens the Actions panel,
    ///   in the same frame, are the panel's too: the ⌘ shortcuts are
    ///   looked at first, and the rest only if the panel did not open.
    /// - Space runs its command when it is released, and only if no pointer
    ///   button went down while it was held: holding Space is how the canvas
    ///   is panned.
    pub fn triggered(&mut self, ctx: &Context, keyboard: Keyboard) -> Vec<CommandId> {
        let mut keyboard = keyboard;
        let mut out = Vec::new();

        // Most specific shortcuts first.
        let mut bindings: Vec<(KeyboardShortcut, CommandId)> = CommandId::ALL
            .iter()
            .flat_map(|id| {
                id.shortcut()
                    .into_iter()
                    .chain(id.alternate_shortcuts().iter().copied())
                    .map(|shortcut| (shortcut, *id))
            })
            .filter(|(shortcut, _)| shortcut.logical_key != Key::Space)
            .collect();
        // The ⌘ shortcuts before the rest, so that the keys after the one
        // that opens the Actions panel are left to it.
        bindings.sort_by_key(|(shortcut, _)| {
            (
                !shortcut.modifiers.command,
                std::cmp::Reverse(modifier_count(shortcut.modifiers)),
            )
        });

        ctx.input_mut(|input| {
            for (shortcut, id) in bindings {
                if !keyboard.allows(id, &shortcut) {
                    continue;
                }
                // egui ignores a Shift or Alt the shortcut does not ask for, but
                // ⇧2 and ⌥5 are not "2" and "5": the opacity keys are the bare digits.
                if id.opacity_digit().is_some()
                    && pressed_with_shift_or_alt(input, shortcut.logical_key)
                {
                    continue;
                }
                if input.consume_shortcut(&shortcut) && self.is_enabled(id) {
                    out.push(id);
                    // What is typed after opening the panel is its own.
                    if id == CommandId::Actions {
                        keyboard = Keyboard::Typing;
                    }
                }
            }
            let typing = !keyboard.is_editor();

            // The platform turns ⌘X, ⌘C and ⌘V into clipboard events.
            if !typing {
                let mut pasted = None;
                input.events.retain(|event| {
                    let id = match event {
                        Event::Cut => CommandId::Cut,
                        Event::Copy => CommandId::Copy,
                        Event::Paste(text) => {
                            pasted = Some(text.clone());
                            CommandId::Paste
                        }
                        _ => return true,
                    };
                    if self.is_enabled(id) {
                        out.push(id);
                    }
                    false
                });
                if pasted.is_some() {
                    self.pasted = pasted;
                }
            }

            // Space: a tap runs the command, a hold pans.
            if input.key_down(Key::Space) && input.pointer.any_down() {
                self.space_spent = true;
            }
            if input.key_released(Key::Space) {
                let tapped = !self.space_spent && !typing && input.modifiers.is_none();
                self.space_spent = false;
                if tapped
                    && let Some(id) = command_for_key(Key::Space)
                    && self.is_enabled(id)
                {
                    out.push(id);
                }
            }
        });
        out
    }

    /// The commands matching what was typed into the Actions panel, best
    /// match first. An empty query lists every command in menu order.
    ///
    /// A command matches when every word of the query appears in its name or
    /// category. Matches at the start of the name rank above matches at the
    /// start of a later word, which rank above matches inside a word.
    pub fn search(&self, query: &str) -> Vec<CommandId> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut ranked: Vec<(u32, usize, CommandId)> = CommandId::ALL
            .iter()
            .enumerate()
            .filter_map(|(order, id)| match_rank(*id, &words).map(|rank| (rank, order, *id)))
            .collect();
        ranked.sort_by_key(|(rank, order, _)| (*rank, *order));
        ranked.into_iter().map(|(_, _, id)| id).collect()
    }
}

/// Whether `key` was pressed this frame with Shift or Alt held. egui's
/// `consume_key` ignores those two when the shortcut does not ask for them,
/// so a bare ⌘L also takes ⇧⌘L; whoever must tell them apart asks this first.
pub(crate) fn pressed_with_shift_or_alt(input: &egui::InputState, key: Key) -> bool {
    input.events.iter().any(|event| {
        matches!(event, Event::Key { key: pressed, pressed: true, modifiers, .. }
            if *pressed == key && (modifiers.shift || modifiers.alt))
    })
}

fn modifier_count(modifiers: Modifiers) -> u8 {
    u8::from(modifiers.alt)
        + u8::from(modifiers.shift)
        + u8::from(modifiers.ctrl || modifiers.command || modifiers.mac_cmd)
}

/// The command bound to a bare key press.
fn command_for_key(logical_key: Key) -> Option<CommandId> {
    CommandId::ALL.iter().copied().find(|id| {
        id.shortcut()
            .is_some_and(|s| s.modifiers.is_none() && s.logical_key == logical_key)
    })
}

/// How well a command matches the query words: lower is better, `None` is no
/// match.
fn match_rank(id: CommandId, words: &[String]) -> Option<u32> {
    let name = id.name().to_lowercase();
    let category = id.category().label().to_lowercase();
    let mut rank = 0;
    for word in words {
        rank += if name.starts_with(word.as_str()) {
            0
        } else if name
            .split(|c: char| !c.is_alphanumeric())
            .any(|part| part.starts_with(word.as_str()))
        {
            1
        } else if name.contains(word.as_str()) {
            2
        } else if category.starts_with(word.as_str()) {
            3
        } else {
            return None;
        };
    }
    Some(rank)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_described() {
        let mut seen = HashSet::new();
        for id in CommandId::ALL {
            assert!(seen.insert(*id), "{id:?} is listed twice");
            assert!(!id.name().is_empty());
        }
        for category in Category::ALL {
            assert!(
                CommandId::ALL.iter().any(|id| id.category() == category),
                "{category:?} has no commands"
            );
        }
    }

    #[test]
    fn commands_say_scene_not_artboard() {
        for id in CommandId::ALL {
            assert!(!id.name().to_lowercase().contains("artboard"), "{id:?}");
        }
        assert_eq!(CommandId::ToolArtboard.name(), "Scene");
    }

    #[test]
    fn no_two_commands_share_a_shortcut() {
        let mut seen = HashSet::new();
        for id in CommandId::ALL {
            for shortcut in id.shortcut().iter().chain(id.alternate_shortcuts().iter()) {
                assert!(
                    seen.insert((shortcut.modifiers, shortcut.logical_key)),
                    "{id:?} reuses a shortcut"
                );
            }
        }
    }

    #[test]
    fn commands_can_be_disabled_and_enabled() {
        let mut registry = CommandRegistry::new();
        assert!(registry.is_enabled(CommandId::Undo));
        registry.set_enabled(CommandId::Undo, false);
        assert!(!registry.is_enabled(CommandId::Undo));
        assert!(registry.is_enabled(CommandId::Redo));
        registry.set_enabled(CommandId::Undo, true);
        assert!(registry.is_enabled(CommandId::Undo));
    }

    #[test]
    fn a_disabled_command_says_why() {
        let mut registry = CommandRegistry::new();
        let id = CommandId::ImportMedia;
        registry.set_disabled_reason(id, Some("Needs ffmpeg".into()));
        assert_eq!(registry.disabled_reason(id), None, "it is enabled");
        registry.set_enabled(id, false);
        assert_eq!(registry.disabled_reason(id), Some("Needs ffmpeg"));
        registry.set_disabled_reason(id, None);
        assert_eq!(registry.disabled_reason(id), None);
    }

    #[test]
    fn an_empty_query_lists_everything_in_order() {
        let registry = CommandRegistry::new();
        assert_eq!(registry.search(""), CommandId::ALL);
        assert_eq!(registry.search("   "), CommandId::ALL);
    }

    #[test]
    fn search_ranks_name_starts_first() {
        let registry = CommandRegistry::new();
        let found = registry.search("zoom");
        assert_eq!(
            found,
            [
                CommandId::ZoomIn,
                CommandId::ZoomOut,
                CommandId::ZoomToFit,
                CommandId::ZoomTo100
            ]
        );
        // "sel" starts "Select all" and "Select", starts a later word of
        // "Group selection" and "Frame selection", and is buried inside
        // "Deselect".
        assert_eq!(
            registry.search("sel"),
            [
                CommandId::SelectAll,
                CommandId::ToolSelect,
                CommandId::Group,
                CommandId::FrameSelection,
                CommandId::Deselect
            ]
        );
    }

    #[test]
    fn search_needs_every_word_and_ignores_case() {
        let registry = CommandRegistry::new();
        assert_eq!(registry.search("THEME dark"), [CommandId::ThemeDark]);
        assert_eq!(registry.search("save as"), [CommandId::SaveAs]);
        assert!(registry.search("no such command").is_empty());
        // A category name finds its commands.
        assert!(registry.search("playback").contains(&CommandId::PlayPause));
    }

    /// Runs one frame with `events` and returns the commands triggered.
    fn frame(ctx: &Context, registry: &mut CommandRegistry, events: Vec<Event>) -> Vec<CommandId> {
        let mut triggered = Vec::new();
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let keyboard = Keyboard::of(ui.ctx(), false);
            triggered = registry.triggered(ui.ctx(), keyboard);
        });
        // Nothing is drawn in these tests, so the font texture is not needed.
        output.textures_delta.clear();
        triggered
    }

    fn key_event(modifiers: Modifiers, logical_key: Key, pressed: bool) -> Event {
        Event::Key {
            key: logical_key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn press(modifiers: Modifiers, logical_key: Key) -> Vec<Event> {
        vec![key_event(modifiers, logical_key, true)]
    }

    #[test]
    fn a_shortcut_runs_its_command_once() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::COMMAND, Key::P)),
            [CommandId::Actions]
        );
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::NONE, Key::R)),
            [CommandId::ToolRectangle]
        );
        // Shift+1 is "!" to egui, and that still zooms to fit.
        assert_eq!(
            frame(
                &ctx,
                &mut registry,
                press(Modifiers::SHIFT, Key::Exclamationmark)
            ),
            [CommandId::ZoomToFit]
        );
        // Nothing pressed, nothing runs.
        assert!(frame(&ctx, &mut registry, Vec::new()).is_empty());
    }

    #[test]
    fn the_more_specific_shortcut_wins() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        let shift_command = Modifiers::COMMAND.plus(Modifiers::SHIFT);
        assert_eq!(
            frame(&ctx, &mut registry, press(shift_command, Key::Z)),
            [CommandId::Redo]
        );
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::COMMAND, Key::Z)),
            [CommandId::Undo]
        );
        // L is the line, the arrow is Shift and L as in Figma, and loop
        // playback is Option and L.
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::NONE, Key::L)),
            [CommandId::ToolLine]
        );
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::SHIFT, Key::L)),
            [CommandId::ToolArrow]
        );
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::ALT, Key::L)),
            [CommandId::ToggleLoop]
        );
        // ⌘S saves; plain S is the scene tool.
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::COMMAND, Key::S)),
            [CommandId::Save]
        );
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::NONE, Key::S)),
            [CommandId::ToolArtboard]
        );
    }

    #[test]
    fn easing_has_shortcuts_that_leave_copy_and_paste_alone() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        let all = Modifiers::COMMAND
            .plus(Modifiers::ALT)
            .plus(Modifiers::SHIFT);
        assert_eq!(
            frame(&ctx, &mut registry, press(all, Key::C)),
            [CommandId::CopyEasing]
        );
        assert_eq!(
            frame(&ctx, &mut registry, press(all, Key::V)),
            [CommandId::PasteEasing]
        );
        // ⌘C and ⌘V stay Copy and Paste.
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::COMMAND, Key::C)),
            [CommandId::Copy]
        );
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::COMMAND, Key::V)),
            [CommandId::Paste]
        );
        let shortcut = CommandId::CopyEasing.shortcut().unwrap();
        assert_eq!(shortcut_text(&shortcut, true), "⌥⇧⌘C");
        // The actions' commands are chosen from menus.
        assert_eq!(CommandId::CopyActions.shortcut(), None);
        assert_eq!(CommandId::PasteActions.shortcut(), None);
    }

    #[test]
    fn disabled_commands_ignore_their_shortcuts() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        registry.set_enabled(CommandId::Undo, false);
        assert!(frame(&ctx, &mut registry, press(Modifiers::COMMAND, Key::Z)).is_empty());
        registry.set_enabled(CommandId::Undo, true);
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::COMMAND, Key::Z)),
            [CommandId::Undo]
        );
    }

    #[test]
    fn alternate_keys_run_the_same_command() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::COMMAND, Key::Equals)),
            [CommandId::ZoomIn]
        );
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::NONE, Key::Delete)),
            [CommandId::Delete]
        );
    }

    #[test]
    fn clipboard_events_become_commands() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        assert_eq!(
            frame(&ctx, &mut registry, vec![Event::Copy]),
            [CommandId::Copy]
        );
        assert_eq!(registry.take_pasted(), None);
        assert_eq!(
            frame(&ctx, &mut registry, vec![Event::Paste("x".to_owned())]),
            [CommandId::Paste]
        );
        assert_eq!(registry.take_pasted().as_deref(), Some("x"));
        assert_eq!(registry.take_pasted(), None, "taken once");
    }

    #[test]
    fn labels_say_more_than_names() {
        let mut registry = CommandRegistry::new();
        assert_eq!(registry.label(CommandId::Undo), "Undo");
        registry.set_label(CommandId::Undo, Some("Undo Move".to_owned()));
        assert_eq!(registry.label(CommandId::Undo), "Undo Move");
        assert_eq!(registry.label(CommandId::Redo), "Redo");
        registry.set_label(CommandId::Undo, None);
        assert_eq!(registry.label(CommandId::Undo), "Undo");
    }

    #[test]
    fn a_tap_on_space_plays_but_holding_it_to_pan_does_not() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        let space = |pressed| vec![key_event(Modifiers::NONE, Key::Space, pressed)];

        // Down does nothing yet; up runs the command.
        assert!(frame(&ctx, &mut registry, space(true)).is_empty());
        assert_eq!(
            frame(&ctx, &mut registry, space(false)),
            [CommandId::PlayPause]
        );

        // Down, a pointer press (a pan), up: no command.
        assert!(frame(&ctx, &mut registry, space(true)).is_empty());
        let pointer = |pressed| {
            vec![Event::PointerButton {
                pos: egui::pos2(10.0, 10.0),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]
        };
        assert!(frame(&ctx, &mut registry, pointer(true)).is_empty());
        assert!(frame(&ctx, &mut registry, pointer(false)).is_empty());
        assert!(frame(&ctx, &mut registry, space(false)).is_empty());

        // The next tap works again.
        assert!(frame(&ctx, &mut registry, space(true)).is_empty());
        assert_eq!(
            frame(&ctx, &mut registry, space(false)),
            [CommandId::PlayPause]
        );
    }

    #[test]
    fn while_typing_only_the_apps_own_commands_run() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        let typing = |ctx: &Context, registry: &mut CommandRegistry, events: Vec<Event>| {
            let mut triggered = Vec::new();
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                triggered = registry.triggered(ui.ctx(), Keyboard::Typing);
            });
            output.textures_delta.clear();
            triggered
        };
        // Letters, digits, "<" and "!" are typed, not tools, playback or
        // zoom; Backspace and ⌘Z edit the text, not the document.
        for (modifiers, key) in [
            (Modifiers::NONE, Key::R),
            (Modifiers::NONE, Key::Period),
            (Modifiers::SHIFT, Key::Comma),
            (Modifiers::SHIFT, Key::Exclamationmark),
            (Modifiers::NONE, Key::Backspace),
            (Modifiers::COMMAND, Key::Z),
            (Modifiers::COMMAND, Key::A),
        ] {
            assert!(
                typing(&ctx, &mut registry, press(modifiers, key)).is_empty(),
                "{modifiers:?} {key:?}"
            );
        }
        let space = vec![
            key_event(Modifiers::NONE, Key::Space, true),
            key_event(Modifiers::NONE, Key::Space, false),
        ];
        assert!(typing(&ctx, &mut registry, space).is_empty());
        assert!(typing(&ctx, &mut registry, vec![Event::Copy]).is_empty());
        // Saving and the Actions panel still work: ⌘P closes it again while
        // its search field has the keyboard.
        assert_eq!(
            typing(&ctx, &mut registry, press(Modifiers::COMMAND, Key::S)),
            [CommandId::Save]
        );
        for key in [Key::P, Key::K] {
            assert_eq!(
                typing(&ctx, &mut registry, press(Modifiers::COMMAND, key)),
                [CommandId::Actions]
            );
        }
        // A plain P typed there is a letter, not the Pen, and Option and L
        // types a character too.
        assert!(typing(&ctx, &mut registry, press(Modifiers::NONE, Key::P)).is_empty());
        assert!(typing(&ctx, &mut registry, press(Modifiers::ALT, Key::L)).is_empty());
        // A digit typed is a digit, not an opacity.
        for key in [Key::Num0, Key::Num1, Key::Num5, Key::Num9] {
            assert!(typing(&ctx, &mut registry, press(Modifiers::NONE, key)).is_empty());
        }
        // Hiding the interface is the app's own, so it works from a field:
        // it is how to get the panels back.
        assert_eq!(
            typing(
                &ctx,
                &mut registry,
                press(Modifiers::COMMAND, Key::Backslash)
            ),
            [CommandId::ToggleInterface]
        );
        // ⌘R, ⇧⌘H, ⇧⌘L and ⌥⌘G belong to the text as the other Edit commands do.
        for (modifiers, key) in [
            (Modifiers::COMMAND, Key::R),
            (Modifiers::COMMAND | Modifiers::SHIFT, Key::H),
            (Modifiers::COMMAND | Modifiers::SHIFT, Key::L),
            (Modifiers::COMMAND | Modifiers::ALT, Key::G),
        ] {
            assert!(typing(&ctx, &mut registry, press(modifiers, key)).is_empty());
        }
    }

    #[test]
    fn command_p_opens_actions_and_never_picks_the_pen() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        // ⌘P is the shortcut shown; ⌘K, which Figma has too, is the second.
        assert_eq!(
            CommandId::Actions.shortcut_label().as_deref(),
            Some(if cfg!(target_os = "macos") {
                "⌘P"
            } else {
                "Ctrl+P"
            })
        );
        for key in [Key::P, Key::K] {
            assert_eq!(
                frame(&ctx, &mut registry, press(Modifiers::COMMAND, key)),
                [CommandId::Actions]
            );
        }
        // The plain key still picks the Pen, and only that.
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::NONE, Key::P)),
            [CommandId::ToolPen]
        );
        assert_eq!(CommandId::ToolPen.shortcut_label().as_deref(), Some("P"));
    }

    #[test]
    fn the_actions_shortcut_leaves_its_longer_cousin_alone() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        assert_eq!(
            frame(
                &ctx,
                &mut registry,
                press(Modifiers::COMMAND.plus(Modifiers::ALT), Key::K)
            ),
            [CommandId::CreateComponent]
        );
    }

    #[test]
    fn keys_pressed_with_the_actions_shortcut_are_the_panels() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        for key in [Key::P, Key::K] {
            let mut events = press(Modifiers::COMMAND, key);
            events.extend(press(Modifiers::NONE, Key::R));
            events.extend(press(Modifiers::SHIFT, Key::Exclamationmark));
            assert_eq!(frame(&ctx, &mut registry, events), [CommandId::Actions]);
        }
    }

    #[test]
    fn a_field_with_the_keyboard_makes_it_typing() {
        let ctx = Context::default();
        let mut seen = Vec::new();
        let mut text = String::new();
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                seen.push(Keyboard::of(ui.ctx(), false));
                let field = ui.text_edit_singleline(&mut text);
                field.request_focus();
                seen.push(Keyboard::of(ui.ctx(), false));
                seen.push(Keyboard::of(ui.ctx(), true));
            });
            output.textures_delta.clear();
        }
        assert_eq!(
            seen,
            [
                Keyboard::Editor,
                Keyboard::Typing,
                Keyboard::Typing,
                Keyboard::Typing,
                Keyboard::Typing,
                Keyboard::Typing
            ]
        );
        assert!(Keyboard::Editor.is_editor());
        assert!(!Keyboard::Typing.is_editor());
    }

    const ARRANGE_COMMANDS_FOR_TESTS: [CommandId; 3] = [
        CommandId::AlignLeft,
        CommandId::DistributeHorizontal,
        CommandId::TidyUp,
    ];

    /// The modifiers a command's shortcut is pressed with.
    fn modifiers_of(id: CommandId) -> Modifiers {
        id.shortcut().expect("it has a shortcut").modifiers
    }

    #[test]
    fn the_align_and_distribute_shortcuts_are_figmas() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        for (id, key) in [
            (CommandId::AlignLeft, Key::A),
            (CommandId::AlignRight, Key::D),
            (CommandId::AlignTop, Key::W),
            (CommandId::AlignBottom, Key::S),
            (CommandId::AlignHorizontalCenter, Key::H),
            (CommandId::AlignVerticalCenter, Key::V),
            (CommandId::DistributeHorizontal, Key::H),
            (CommandId::DistributeVertical, Key::V),
            (CommandId::TidyUp, Key::T),
        ] {
            assert_eq!(id.category(), Category::Arrange, "{id:?}");
            assert_eq!(
                frame(&ctx, &mut registry, press(modifiers_of(id), key)),
                [id],
                "{id:?}"
            );
        }
        // Option (Alt) alone aligns; with Control (Ctrl and Alt elsewhere) it
        // distributes and tidies up.
        assert_eq!(modifiers_of(CommandId::AlignLeft), Modifiers::ALT);
        assert!(modifiers_of(CommandId::TidyUp).alt);
        assert_ne!(
            modifiers_of(CommandId::DistributeVertical),
            modifiers_of(CommandId::AlignVerticalCenter)
        );
    }

    #[test]
    fn option_with_a_tool_key_aligns_and_leaves_the_tool_alone() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        // S and V are tools on their own; A is not one any more.
        for (alone, with_alt, align) in [
            (Key::S, Key::S, CommandId::AlignBottom),
            (Key::V, Key::V, CommandId::AlignVerticalCenter),
        ] {
            assert_eq!(
                frame(&ctx, &mut registry, press(Modifiers::ALT, with_alt)),
                [align]
            );
            assert_eq!(
                frame(&ctx, &mut registry, press(Modifiers::NONE, alone)),
                [command_for_key(alone).unwrap()]
            );
        }
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::ALT, Key::A)),
            [CommandId::AlignLeft]
        );
        assert!(frame(&ctx, &mut registry, press(Modifiers::NONE, Key::A)).is_empty());
        // Even while the command cannot run, the tool does not take its key.
        registry.set_enabled(CommandId::AlignLeft, false);
        assert!(frame(&ctx, &mut registry, press(Modifiers::ALT, Key::A)).is_empty());
    }

    #[test]
    fn the_arrange_shortcuts_type_when_a_field_has_the_keyboard() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        for id in [
            CommandId::AlignLeft,
            CommandId::DistributeHorizontal,
            CommandId::TidyUp,
        ] {
            let mut triggered = Vec::new();
            let input = egui::RawInput {
                events: press(modifiers_of(id), id.shortcut().unwrap().logical_key),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                triggered = registry.triggered(ui.ctx(), Keyboard::Typing);
            });
            output.textures_delta.clear();
            assert!(triggered.is_empty(), "{id:?} ran while typing");
        }
    }

    #[test]
    fn a_typed_in_field_keeps_every_arrange_shortcut_even_those_with_the_command_key() {
        // Off a Mac the last three are Ctrl+Alt, which carries the command
        // modifier: the rule must stop them as it stops the Edit commands.
        let with_command = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::ALT), Key::T);
        for id in ARRANGE_COMMANDS_FOR_TESTS {
            assert!(!Keyboard::Typing.allows(id, &with_command), "{id:?}");
            assert!(Keyboard::Editor.allows(id, &with_command), "{id:?}");
        }
        // The app's own commands still work while typing.
        assert!(Keyboard::Typing.allows(CommandId::Save, &cmd(Key::S).unwrap()));
    }

    #[test]
    fn the_arrange_menu_comes_after_edit_and_the_actions_panel_finds_its_commands() {
        let order = Category::ALL;
        let edit = order.iter().position(|c| *c == Category::Edit).unwrap();
        assert_eq!(order[edit + 1], Category::Arrange);
        assert_eq!(Category::Arrange.label(), "Arrange");
        let registry = CommandRegistry::new();
        assert_eq!(
            registry.search("align"),
            [
                CommandId::AlignLeft,
                CommandId::AlignHorizontalCenter,
                CommandId::AlignRight,
                CommandId::AlignTop,
                CommandId::AlignVerticalCenter,
                CommandId::AlignBottom
            ]
        );
        assert_eq!(
            registry.search("distribute"),
            [
                CommandId::DistributeHorizontal,
                CommandId::DistributeVertical
            ]
        );
        assert_eq!(registry.search("tidy"), [CommandId::TidyUp]);
        assert_eq!(registry.search("arrange").len(), 9);
        // "center" finds the two that align on a center.
        assert!(
            registry
                .search("center")
                .contains(&CommandId::AlignHorizontalCenter)
        );
    }

    #[test]
    fn the_arrange_shortcuts_read_the_way_each_platform_writes_them() {
        let (left, distribute, tidy) = if cfg!(target_os = "macos") {
            ("⌥A", "⌃⌥H", "⌃⌥T")
        } else {
            ("Alt+A", "Ctrl+Alt+H", "Ctrl+Alt+T")
        };
        assert_eq!(CommandId::AlignLeft.shortcut_label().as_deref(), Some(left));
        assert_eq!(
            CommandId::DistributeHorizontal.shortcut_label().as_deref(),
            Some(distribute)
        );
        assert_eq!(CommandId::TidyUp.shortcut_label().as_deref(), Some(tidy));
    }

    #[test]
    fn a_hint_is_kept_for_a_command_until_it_is_taken_away() {
        let mut registry = CommandRegistry::new();
        assert_eq!(registry.hint(CommandId::AlignLeft), None);
        registry.set_hint(CommandId::AlignLeft, Some("Line up".to_owned()));
        assert_eq!(registry.hint(CommandId::AlignLeft), Some("Line up"));
        assert_eq!(registry.hint(CommandId::AlignTop), None);
        registry.set_hint(CommandId::AlignLeft, None);
        assert_eq!(registry.hint(CommandId::AlignLeft), None);
    }

    #[test]
    fn the_keys_are_figmas() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        let command_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let mut expect = |modifiers: Modifiers, key: Key, ran: &[CommandId]| {
            assert_eq!(
                frame(&ctx, &mut registry, press(modifiers, key)),
                ran,
                "{modifiers:?} {key:?}"
            );
        };
        // The tools. S is the Scene tool on purpose (Slice in Figma), A picks
        // nothing, F is the frame, L the line, ⇧L the arrow and I nothing
        // until the eyedropper exists. The image tool is ⇧⌘K, and Import
        // image or SVG… keeps ⇧⌘I.
        expect(Modifiers::NONE, Key::S, &[CommandId::ToolArtboard]);
        expect(Modifiers::NONE, Key::A, &[]);
        expect(Modifiers::NONE, Key::F, &[CommandId::ToolFrame]);
        expect(Modifiers::NONE, Key::L, &[CommandId::ToolLine]);
        expect(Modifiers::SHIFT, Key::L, &[CommandId::ToolArrow]);
        expect(Modifiers::NONE, Key::I, &[]);
        expect(command_shift, Key::K, &[CommandId::ToolImage]);
        expect(command_shift, Key::I, &[CommandId::ImportImage]);
        // Loop playback is nobody's but ours: Option and L.
        expect(Modifiers::ALT, Key::L, &[CommandId::ToggleLoop]);
        // ⇧0 is 100%, and ⌘0 still is.
        expect(Modifiers::SHIFT, Key::Num0, &[CommandId::ZoomTo100]);
        expect(Modifiers::COMMAND, Key::Num0, &[CommandId::ZoomTo100]);
        // The number keys set the opacity: 1 to 9 are 10% to 90%, 0 is 100%.
        for (key, ran) in [
            (Key::Num1, CommandId::Opacity10),
            (Key::Num5, CommandId::Opacity50),
            (Key::Num9, CommandId::Opacity90),
            (Key::Num0, CommandId::Opacity100),
        ] {
            expect(Modifiers::NONE, key, &[ran]);
        }
        // The layer commands that had no key.
        expect(command_shift, Key::H, &[CommandId::ToggleHidden]);
        expect(command_shift, Key::L, &[CommandId::ToggleLocked]);
        expect(Modifiers::COMMAND, Key::R, &[CommandId::RenameLayer]);
        expect(
            Modifiers::COMMAND | Modifiers::ALT,
            Key::G,
            &[CommandId::FrameSelection],
        );
        // Hide or show the interface.
        expect(
            Modifiers::COMMAND,
            Key::Backslash,
            &[CommandId::ToggleInterface],
        );
        // Group and Ungroup are as they were, and Enter still edits the
        // points of a path.
        expect(Modifiers::COMMAND, Key::G, &[CommandId::Group]);
        expect(command_shift, Key::G, &[CommandId::Ungroup]);
        expect(Modifiers::NONE, Key::Enter, &[CommandId::EditPoints]);
        // ⌘P and ⌘K both open the Actions panel.
        expect(Modifiers::COMMAND, Key::P, &[CommandId::Actions]);
        expect(Modifiers::COMMAND, Key::K, &[CommandId::Actions]);
        // M is ours, and the Star tool has no key.
        expect(Modifiers::NONE, Key::M, &[CommandId::SwitchMode]);
        assert_eq!(CommandId::ToolStar.shortcut(), None);
        // ⌃⇧? lists the shortcuts, with the slash key that types it too.
        let control_shift = modifiers_of(CommandId::ShowShortcuts);
        expect(
            control_shift,
            Key::Questionmark,
            &[CommandId::ShowShortcuts],
        );
        expect(control_shift, Key::Slash, &[CommandId::ShowShortcuts]);
    }

    #[test]
    fn the_help_menu_has_the_keyboard_shortcuts() {
        let help: Vec<CommandId> = CommandId::ALL
            .iter()
            .copied()
            .filter(|id| id.category() == Category::Help)
            .collect();
        assert_eq!(help, [CommandId::ShowShortcuts]);
        assert_eq!(Category::Help.label(), "Help");
        assert_eq!(Category::ALL.last(), Some(&Category::Help));
        let keys = CommandId::ShowShortcuts.shortcut().unwrap();
        assert!(keys.modifiers.shift);
        assert_eq!(
            shortcut_text(&keys, true),
            "⌃⇧?",
            "Control and Shift on a Mac"
        );
        // Found by its name or by its menu.
        let registry = CommandRegistry::new();
        assert_eq!(registry.search("keyboard"), [CommandId::ShowShortcuts]);
        assert_eq!(registry.search("help"), [CommandId::ShowShortcuts]);
        // Control and Shift stay out of a field that is typed into.
        if cfg!(target_os = "macos") {
            assert!(!Keyboard::Typing.allows(CommandId::ShowShortcuts, &keys));
        }
        assert!(Keyboard::Editor.allows(CommandId::ShowShortcuts, &keys));
    }

    #[test]
    fn the_number_keys_are_the_opacity_commands() {
        let ctx = Context::default();
        let mut registry = CommandRegistry::new();
        let digits = [
            (Key::Num1, CommandId::Opacity10),
            (Key::Num2, CommandId::Opacity20),
            (Key::Num3, CommandId::Opacity30),
            (Key::Num4, CommandId::Opacity40),
            (Key::Num5, CommandId::Opacity50),
            (Key::Num6, CommandId::Opacity60),
            (Key::Num7, CommandId::Opacity70),
            (Key::Num8, CommandId::Opacity80),
            (Key::Num9, CommandId::Opacity90),
            (Key::Num0, CommandId::Opacity100),
        ];
        for (key, id) in digits {
            assert_eq!(
                frame(&ctx, &mut registry, press(Modifiers::NONE, key)),
                [id]
            );
            assert_eq!(id.category(), Category::Edit);
        }
        // Each knows its digit, and only they do: 1 to 9, then 0.
        let found: Vec<u8> = CommandId::ALL
            .iter()
            .filter_map(|id| id.opacity_digit())
            .collect();
        assert_eq!(found, [1, 2, 3, 4, 5, 6, 7, 8, 9, 0]);
        // Shift and 0 is the zoom, not 100%.
        assert_eq!(
            frame(&ctx, &mut registry, press(Modifiers::SHIFT, Key::Num0)),
            [CommandId::ZoomTo100]
        );
        // Shift or Option with a digit is not the opacity (⇧2 is Figma's zoom to
        // selection, which is not here yet): it runs nothing.
        for (modifiers, key) in [
            (Modifiers::SHIFT, Key::Num2),
            (Modifiers::ALT, Key::Num5),
            (Modifiers::SHIFT | Modifiers::ALT, Key::Num9),
        ] {
            assert_eq!(
                frame(&ctx, &mut registry, press(modifiers, key)),
                Vec::<CommandId>::new()
            );
        }
        // The Actions panel finds them by "opacity".
        assert_eq!(registry.search("opacity").len(), 10);
    }

    #[test]
    fn the_keys_that_differ_from_figma_say_so() {
        let differ: Vec<CommandId> = CommandId::ALL
            .iter()
            .copied()
            .filter(|id| id.figma_difference().is_some())
            .collect();
        // S is the Scene tool, M switches the tab, and loop has its own key.
        assert_eq!(
            differ,
            [
                CommandId::SwitchMode,
                CommandId::ToggleLoop,
                CommandId::ToolArtboard
            ]
        );
    }

    #[test]
    fn specific_shortcuts_sort_before_general_ones() {
        let redo = CommandId::Redo.shortcut().unwrap();
        let undo = CommandId::Undo.shortcut().unwrap();
        assert!(modifier_count(redo.modifiers) > modifier_count(undo.modifiers));
        assert_eq!(command_for_key(Key::Space), Some(CommandId::PlayPause));
        assert_eq!(command_for_key(Key::F20), None);
    }
}
