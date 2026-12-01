use std::io::Write as _;
use std::path::Path;

use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::{Deserialize, Serialize};

/// The overlay key a fresh install binds, and what any unusable saved key falls back to.
pub const DEFAULT_OVERLAY_HOTKEY: &str = "Alt+O";

/// The overlay keys Settings offers on Windows. Only these ever reach the global-shortcut plugin:
/// each is known to parse and to be a key a game rarely needs, so a hand-edited preferences file
/// or a stray command can never hand the plugin a string it would refuse at startup.
pub const WINDOWS_HOTKEY_OPTIONS: &[&str] = &[
    DEFAULT_OVERLAY_HOTKEY,
    "Alt+T",
    "Alt+W",
    "Ctrl+Shift+O",
    "Ctrl+Alt+O",
    "F8",
    "F9",
    "F10",
];

/// Minimum and maximum logical dimensions we will restore for the main window, so a minimized
/// (0×0) or corrupted saved size can never trap the app off-screen or unusable.
pub const MIN_WINDOW_WIDTH: u32 = 360;
pub const MIN_WINDOW_HEIGHT: u32 = 240;
pub const MAX_WINDOW_DIMENSION: u32 = 16_384;

/// Last logical size and maximized state of the main window.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SavedWindowSize {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

impl SavedWindowSize {
    pub fn sanitized(self) -> Option<Self> {
        if self.width < MIN_WINDOW_WIDTH
            || self.height < MIN_WINDOW_HEIGHT
            || self.width > MAX_WINDOW_DIMENSION
            || self.height > MAX_WINDOW_DIMENSION
        {
            return None;
        }
        Some(self)
    }
}

/// Preferences the backend owns, so the overlays and mastery views never read browser storage.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Preferences {
    #[serde(default = "default_true")]
    pub mastery_marks: bool,
    #[serde(default = "default_true")]
    pub hide_unowned_founders: bool,
    /// The Windows overlay key, always one of [`WINDOWS_HOTKEY_OPTIONS`]. Linux keeps it at the
    /// default and ignores it: there the desktop's shortcut settings own the key.
    #[serde(default = "default_overlay_hotkey")]
    pub overlay_hotkey: String,
    /// Last logical size and maximized state of the main window, restored on startup.
    #[serde(default)]
    pub window_size: Option<SavedWindowSize>,
    /// Whether warframe.market presence should automatically follow the running Warframe process.
    #[serde(default)]
    pub market_presence_auto: bool,
    /// Desktop notification when a new in-game whisper (chat tab) arrives in `EE.log`.
    #[serde(default = "default_true")]
    pub chat_notifications: bool,
    /// Play a sound chime with in-game whisper notifications.
    #[serde(default = "default_true")]
    pub chat_notification_sound: bool,
    /// Automatically close completed warframe.market sell/buy orders when a trade finishes in-game.
    #[serde(default = "default_true")]
    pub auto_close_orders: bool,
}

fn default_true() -> bool {
    true
}

fn default_overlay_hotkey() -> String {
    DEFAULT_OVERLAY_HOTKEY.to_owned()
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            mastery_marks: true,
            hide_unowned_founders: true,
            overlay_hotkey: default_overlay_hotkey(),
            window_size: None,
            market_presence_auto: false,
            chat_notifications: true,
            chat_notification_sound: true,
            auto_close_orders: true,
        }
    }
}

/// The preset `hotkey` names, spelled the way the presets are. Case and spaces are forgiven
/// (`ctrl + shift + o` is `Ctrl+Shift+O`); anything that is not a preset is refused.
pub fn normalize_overlay_hotkey(hotkey: &str) -> Result<&'static str, String> {
    let wanted: String = hotkey.chars().filter(|c| !c.is_whitespace()).collect();
    if wanted.is_empty() {
        return Err("choose an overlay key".to_owned());
    }
    WINDOWS_HOTKEY_OPTIONS
        .iter()
        .copied()
        .find(|option| option.eq_ignore_ascii_case(&wanted))
        .ok_or_else(|| {
            format!(
                "{} is not an overlay key Warframe Codex offers; choose one of {}",
                hotkey.trim(),
                WINDOWS_HOTKEY_OPTIONS.join(", ")
            )
        })
}

/// A missing, unreadable, or corrupt file reads as marks on. The marks are the default
/// experience, and a broken file must not silently turn a feature off. A saved overlay key that
/// is not a preset reads as the default key, so startup never tries to bind it.
pub fn load_preferences(path: &Path) -> Preferences {
    let mut preferences: Preferences = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    preferences.overlay_hotkey = normalize_overlay_hotkey(&preferences.overlay_hotkey)
        .unwrap_or(DEFAULT_OVERLAY_HOTKEY)
        .to_owned();
    preferences.window_size = preferences.window_size.and_then(SavedWindowSize::sanitized);
    preferences
}

/// Written atomically like the setup status: a crash mid-write leaves the previous file,
/// never half a JSON document.
pub fn save_preferences(path: &Path, preferences: &Preferences) -> std::io::Result<()> {
    let serialized = serde_json::to_vec(preferences).map_err(std::io::Error::other)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    AtomicFile::new(path, OverwriteBehavior::AllowOverwrite)
        .write(|file| file.write_all(&serialized).and_then(|_| file.sync_all()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_corrupt_file_reads_as_marks_on() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tennoscope-preferences.json");
        assert!(load_preferences(&path).mastery_marks);
        std::fs::write(&path, b"{not json").unwrap();
        assert!(load_preferences(&path).mastery_marks);
        std::fs::write(&path, b"{}").unwrap();
        assert!(
            load_preferences(&path).mastery_marks,
            "a missing key keeps the default"
        );
    }

    #[test]
    fn a_saved_choice_reads_back() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tennoscope-preferences.json");
        save_preferences(
            &path,
            &Preferences {
                mastery_marks: false,
                hide_unowned_founders: false,
                overlay_hotkey: "F9".to_owned(),
                window_size: Some(SavedWindowSize {
                    width: 1440,
                    height: 900,
                    maximized: true,
                }),
                market_presence_auto: true,
                chat_notifications: false,
                chat_notification_sound: false,
                auto_close_orders: false,
            },
        )
        .unwrap();
        let loaded = load_preferences(&path);
        assert!(!loaded.mastery_marks);
        assert!(!loaded.hide_unowned_founders);
        assert_eq!(loaded.overlay_hotkey, "F9");
        assert_eq!(
            loaded.window_size,
            Some(SavedWindowSize {
                width: 1440,
                height: 900,
                maximized: true,
            })
        );
        assert!(loaded.market_presence_auto);
        assert!(!loaded.chat_notifications);
        assert!(!loaded.chat_notification_sound);
        assert!(!loaded.auto_close_orders);
    }

    #[test]
    fn invalid_saved_window_sizes_are_ignored() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tennoscope-preferences.json");
        for bad in [
            r#"{"window_size":{"width":0,"height":0}}"#,
            r#"{"window_size":{"width":200,"height":600}}"#,
            r#"{"window_size":{"width":1200,"height":100}}"#,
            r#"{"window_size":{"width":99999,"height":900}}"#,
        ] {
            std::fs::write(&path, bad).unwrap();
            assert_eq!(load_preferences(&path).window_size, None, "{bad}");
        }
    }

    /// Files written before the key was configurable have no `overlay_hotkey`; they keep every
    /// other choice and get the key they always had.
    #[test]
    fn an_older_file_without_a_hotkey_reads_as_alt_o() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tennoscope-preferences.json");
        std::fs::write(
            &path,
            br#"{"mastery_marks":false,"hide_unowned_founders":false}"#,
        )
        .unwrap();
        assert_eq!(
            load_preferences(&path),
            Preferences {
                mastery_marks: false,
                hide_unowned_founders: false,
                overlay_hotkey: "Alt+O".to_owned(),
                window_size: None,
                market_presence_auto: false,
                chat_notifications: true,
                chat_notification_sound: true,
                auto_close_orders: true,
            }
        );
        assert_eq!(
            Preferences::default().overlay_hotkey,
            DEFAULT_OVERLAY_HOTKEY
        );
    }

    #[test]
    fn a_saved_hotkey_that_is_not_a_preset_reads_as_the_default() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tennoscope-preferences.json");
        for saved in [r#""""#, r#""Ctrl+Banana""#, r#""   ""#] {
            std::fs::write(
                &path,
                format!(r#"{{"mastery_marks":false,"overlay_hotkey":{saved}}}"#),
            )
            .unwrap();
            let loaded = load_preferences(&path);
            assert_eq!(loaded.overlay_hotkey, "Alt+O", "{saved}");
            assert!(!loaded.mastery_marks, "the rest of the file still counts");
        }
        std::fs::write(&path, br#"{"overlay_hotkey":"ctrl+shift+o"}"#).unwrap();
        assert_eq!(load_preferences(&path).overlay_hotkey, "Ctrl+Shift+O");
    }

    #[test]
    fn every_preset_is_accepted_and_anything_else_is_refused() {
        for option in WINDOWS_HOTKEY_OPTIONS {
            assert_eq!(normalize_overlay_hotkey(option), Ok(*option));
        }
        assert_eq!(
            normalize_overlay_hotkey(" ctrl + alt + o "),
            Ok("Ctrl+Alt+O")
        );
        assert_eq!(normalize_overlay_hotkey("f10"), Ok("F10"));
        assert_eq!(
            normalize_overlay_hotkey(""),
            Err("choose an overlay key".to_owned())
        );
        let refused = normalize_overlay_hotkey("Super+Q").unwrap_err();
        assert!(
            refused.starts_with("Super+Q is not an overlay key"),
            "{refused}"
        );
        assert!(refused.contains("Alt+O, Alt+T"), "{refused}");
        assert!(normalize_overlay_hotkey("Alt+O+").is_err());
        assert!(normalize_overlay_hotkey("O").is_err());
    }

    #[test]
    fn the_presets_are_distinct_and_start_with_the_default() {
        assert_eq!(WINDOWS_HOTKEY_OPTIONS[0], DEFAULT_OVERLAY_HOTKEY);
        let mut seen = std::collections::HashSet::new();
        for option in WINDOWS_HOTKEY_OPTIONS {
            assert!(seen.insert(option.to_ascii_lowercase()), "{option} twice");
        }
    }
}
