//! What the app remembers between runs.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    export::ExportChoices,
    shell::{LayoutStyle, PanelSizes},
    theme::{Theme, ThemeMode},
};

/// The key the settings are stored under in the app's storage.
pub const STORAGE_KEY: &str = "moshionly-settings";

/// The revision of the settings this version writes. Settings saved before
/// there were revisions read as 0, and [`Settings::load`] brings older ones
/// up to date once.
///
/// 1: docked panels became the default.
pub const REVISION: u32 = 1;

/// Everything that is saved when the app closes and restored when it opens.
///
/// Unknown or missing fields fall back to their defaults, so settings written
/// by an older or newer version still load.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Which [`REVISION`] the settings were saved by; 0 when missing.
    #[serde(default)]
    pub revision: u32,
    /// Light, dark, or following the system.
    pub theme: ThemeMode,
    /// The docked tiling, or floating panels over the canvas.
    pub layout: LayoutStyle,
    /// The sizes of the resizable panels.
    pub panels: PanelSizes,
    /// What the canvas shows besides the design.
    pub view: ViewSettings,
    /// Projects opened or saved lately, the most recent first.
    pub recent: Vec<PathBuf>,
    /// Font families chosen lately, the latest first.
    pub recent_fonts: Vec<String>,
    /// Whether agents outside the app may connect.
    pub agents: AgentSettings,
    /// The Export dialog's last choices.
    pub export: ExportChoices,
    /// Keep a recovery copy of unsaved work, so a crash loses little. On
    /// unless turned off. The settings window (#48) will also set how
    /// often; until then the copy is made a moment after the last change
    /// and at least every half minute.
    pub autosave: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            revision: REVISION,
            theme: ThemeMode::default(),
            layout: LayoutStyle::default(),
            panels: PanelSizes::default(),
            view: ViewSettings::default(),
            recent: Vec::new(),
            recent_fonts: Vec::new(),
            agents: AgentSettings::default(),
            export: ExportChoices::default(),
            autosave: true,
        }
    }
}

/// What the canvas shows besides the design, and keeps between runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewSettings {
    /// Rulers along the top and left edges of the canvas. Off unless turned
    /// on.
    pub rulers: bool,
}

/// Whether agents outside the app (Claude Code, Cursor, the Figma plugin)
/// may reach the open document over MCP.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Run the MCP server on this machine's loopback address while the app
    /// is open. On unless turned off.
    pub serve: bool,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self { serve: true }
    }
}

/// How many recent projects are remembered.
pub const RECENT_LIMIT: usize = 8;

/// How many recently chosen fonts are remembered.
pub const RECENT_FONTS_LIMIT: usize = 8;

impl Settings {
    /// Reads the settings from the app's storage. Anything missing or
    /// unreadable becomes the default, and odd panel sizes are repaired.
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        let mut settings: Self = storage
            .and_then(|storage| eframe::get_value(storage, STORAGE_KEY))
            .unwrap_or_default();
        settings.panels = settings.panels.sanitized(&Theme::light().size);
        if settings.revision < 1 {
            // Floating was the default before, and settings are saved whole,
            // so older settings say floating whether or not it was chosen.
            settings.layout = LayoutStyle::Docked;
        }
        settings.revision = settings.revision.max(REVISION);
        settings
    }

    /// Writes the settings to the app's storage.
    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, self);
    }

    /// Puts `path` at the top of the recent projects, once, keeping at most
    /// [`RECENT_LIMIT`].
    pub fn remember(&mut self, path: &Path) {
        self.recent.retain(|known| known != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT_LIMIT);
    }

    /// Puts `family` at the top of the recently chosen fonts, once, keeping
    /// at most [`RECENT_FONTS_LIMIT`]. Returns whether the list changed.
    pub fn remember_font(&mut self, family: &str) -> bool {
        crate::editor::fonts::remember(&mut self.recent_fonts, family, RECENT_FONTS_LIMIT)
    }

    /// Takes `path` off the recent projects, for example when it cannot be
    /// opened any more.
    pub fn forget(&mut self, path: &Path) {
        self.recent.retain(|known| known != path);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use eframe::Storage as _;

    use super::*;

    #[derive(Default)]
    struct MemoryStorage(HashMap<String, String>);

    impl eframe::Storage for MemoryStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }

        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }

        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }

        fn flush(&mut self) {}
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let mut storage = MemoryStorage::default();
        let settings = Settings {
            revision: REVISION,
            theme: ThemeMode::Dark,
            layout: LayoutStyle::Floating,
            panels: PanelSizes {
                left: 300.0,
                right: 280.0,
                timeline: 320.0,
                chat_open: true,
            },
            view: ViewSettings { rulers: true },
            recent: vec![PathBuf::from("/projects/teaser.moshi")],
            recent_fonts: vec!["Lora".to_owned(), "Inter".to_owned()],
            agents: AgentSettings { serve: false },
            export: ExportChoices {
                scale: 2.0,
                ..ExportChoices::default()
            },
            autosave: false,
        };
        settings.save(&mut storage);
        assert_eq!(Settings::load(Some(&storage)), settings);
    }

    #[test]
    fn rulers_are_off_until_turned_on_and_stay_as_left() {
        assert!(!Settings::default().view.rulers);
        // Settings saved before there were rulers have none.
        assert!(!loaded("(theme: Dark)").view.rulers);
        let mut storage = MemoryStorage::default();
        let mut settings = Settings::default();
        settings.view.rulers = true;
        settings.save(&mut storage);
        assert!(Settings::load(Some(&storage)).view.rulers);
        settings.view.rulers = false;
        settings.save(&mut storage);
        assert!(!Settings::load(Some(&storage)).view.rulers);
    }

    #[test]
    fn settings_from_before_recent_fonts_read_with_none() {
        let mut storage = MemoryStorage::default();
        storage.set_string(STORAGE_KEY, "(theme: Dark)".to_owned());
        let settings = Settings::load(Some(&storage));
        assert!(settings.recent_fonts.is_empty());
        assert_eq!(settings.theme, ThemeMode::Dark);
    }

    #[test]
    fn recently_chosen_fonts_are_kept_latest_first_and_limited() {
        let mut settings = Settings::default();
        for n in 0..12 {
            assert!(settings.remember_font(&format!("Font {n}")));
        }
        assert_eq!(settings.recent_fonts.len(), RECENT_FONTS_LIMIT);
        assert_eq!(settings.recent_fonts[0], "Font 11");
        assert!(!settings.remember_font("Font 11"), "no change");
    }

    #[test]
    fn missing_or_broken_settings_fall_back_to_defaults() {
        assert_eq!(Settings::load(None), Settings::default());
        let mut storage = MemoryStorage::default();
        storage.set_string(STORAGE_KEY, "not settings at all {".to_owned());
        assert_eq!(Settings::load(Some(&storage)), Settings::default());
    }

    #[test]
    fn autosave_is_on_unless_turned_off() {
        assert!(Settings::default().autosave);
        // Settings from before autosave existed.
        assert!(loaded("(theme: Dark)").autosave);
        assert!(!loaded("(autosave: false)").autosave);
        assert!(loaded("(autosave: true)").autosave);
    }

    #[test]
    fn docked_panels_are_the_default() {
        assert_eq!(Settings::default().layout, LayoutStyle::Docked);
        assert_eq!(LayoutStyle::ALL[0], LayoutStyle::Docked, "first in menus");
        assert_eq!(Settings::load(None).layout, LayoutStyle::Docked);
    }

    #[test]
    fn settings_saved_before_revisions_switch_to_docked_panels_once() {
        // What an older version wrote: floating, its default, and no revision.
        let mut storage = MemoryStorage::default();
        storage.set_string(STORAGE_KEY, "(theme: Dark, layout: floating)".to_owned());
        let mut settings = Settings::load(Some(&storage));
        assert_eq!(settings.layout, LayoutStyle::Docked);
        assert_eq!(settings.revision, REVISION);
        assert_eq!(settings.theme, ThemeMode::Dark, "the rest is kept");

        // Floating chosen afterwards sticks.
        settings.layout = LayoutStyle::Floating;
        settings.save(&mut storage);
        assert_eq!(Settings::load(Some(&storage)).layout, LayoutStyle::Floating);
        let again = Settings::load(Some(&storage));
        again.save(&mut storage);
        assert_eq!(Settings::load(Some(&storage)).layout, LayoutStyle::Floating);
    }

    /// The settings stored as `text`, read back.
    fn loaded(text: &str) -> Settings {
        let mut storage = MemoryStorage::default();
        storage.set_string(STORAGE_KEY, text.to_owned());
        Settings::load(Some(&storage))
    }

    #[test]
    fn settings_with_a_width_for_the_chat_still_load_with_the_larger_one() {
        let panel_max = Theme::light().size.panel_max;
        // What the version with two widths wrote: the chat's was wider.
        let both = loaded(
            "(panels: (left: 248.0, right: 264.0, chat: 360.0, timeline: 248.0, chat_open: true))",
        );
        assert_eq!(both.panels.right, 360.0);
        assert_eq!(both.panels.left, 248.0);
        assert!(both.panels.chat_open, "the rest is kept");
        // The other way round: the panel keeps the wider one it had.
        assert_eq!(
            loaded("(panels: (right: 400.0, chat: 300.0))").panels.right,
            400.0
        );
        // Without one for the chat, the panel's own width.
        assert_eq!(loaded("(panels: (right: 250.0))").panels.right, 250.0);
        assert_eq!(
            loaded("(panels: (right: 250.0, left: 230.0))").panels.left,
            230.0
        );
        // With nothing but the chat's: it is the width.
        assert_eq!(loaded("(panels: (chat: 350.0))").panels.right, 350.0);
        // Over the limits it is brought back, as any width is.
        assert_eq!(
            loaded("(panels: (right: 264.0, chat: 9000.0))")
                .panels
                .right,
            panel_max
        );
        assert_eq!(
            loaded("(panels: (right: 264.0, chat: 20.0))").panels.right,
            264.0
        );
        // Settings from before panels were remembered at all.
        assert_eq!(loaded("(theme: Dark)").panels, PanelSizes::default());
    }

    #[test]
    fn the_old_chat_width_is_taken_once_and_not_written_again() {
        let mut storage = MemoryStorage::default();
        storage.set_string(
            STORAGE_KEY,
            "(panels: (right: 264.0, chat: 360.0, chat_open: false))".to_owned(),
        );
        let mut settings = Settings::load(Some(&storage));
        assert_eq!(settings.panels.right, 360.0);

        // Saved again, the file says the one width and nothing for the chat.
        settings.save(&mut storage);
        let text = storage.get_string(STORAGE_KEY).unwrap();
        assert!(!text.contains("chat:"), "{text}");
        let again = Settings::load(Some(&storage));
        assert_eq!(again.panels.right, 360.0);

        // A narrower panel stays narrower: nothing takes the larger of it
        // and the default chat width again.
        settings.panels.right = 280.0;
        settings.save(&mut storage);
        assert_eq!(Settings::load(Some(&storage)).panels.right, 280.0);
        Settings::load(Some(&storage)).save(&mut storage);
        assert_eq!(Settings::load(Some(&storage)).panels.right, 280.0);
    }

    #[test]
    fn recent_projects_keep_the_latest_first_and_once() {
        let mut settings = Settings::default();
        for n in 0..12 {
            settings.remember(Path::new(&format!("/p/{n}.moshi")));
        }
        assert_eq!(settings.recent.len(), RECENT_LIMIT);
        assert_eq!(settings.recent[0], Path::new("/p/11.moshi"));
        settings.remember(Path::new("/p/8.moshi"));
        assert_eq!(settings.recent[0], Path::new("/p/8.moshi"));
        assert_eq!(
            settings
                .recent
                .iter()
                .filter(|p| p.as_path() == Path::new("/p/8.moshi"))
                .count(),
            1
        );
        settings.forget(Path::new("/p/8.moshi"));
        assert_eq!(settings.recent[0], Path::new("/p/11.moshi"));
    }

    #[test]
    fn partial_settings_keep_what_they_have() {
        let mut storage = MemoryStorage::default();
        storage.set_string(STORAGE_KEY, "(theme: Light)".to_owned());
        let settings = Settings::load(Some(&storage));
        assert_eq!(settings.theme, ThemeMode::Light);
        assert_eq!(settings.panels, PanelSizes::default());
        assert!(
            settings.agents.serve,
            "agents may connect unless turned off"
        );

        storage.set_string(
            STORAGE_KEY,
            "(panels: (left: 99999.0, chat_open: true))".to_owned(),
        );
        let settings = Settings::load(Some(&storage));
        assert_eq!(settings.panels.left, Theme::light().size.panel_max);
        assert!(settings.panels.chat_open);
    }
}
