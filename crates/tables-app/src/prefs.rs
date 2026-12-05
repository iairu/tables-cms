//! What the software remembers for the person using it, across projects:
//! kept in the user's configuration folder, never in a project file.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::Mode;

/// The software's own settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// `light`, or anything else for dark.
    pub theme: String,
    /// Where the settings are kept; nowhere for a test or a screenshot run.
    #[serde(skip)]
    file: Option<PathBuf>,
}

impl Prefs {
    /// The settings of this user, or the defaults when there are none yet.
    pub fn load() -> Self {
        let file = dirs::config_dir().map(|dir| dir.join("tables-cms").join("settings.json"));
        let mut prefs: Prefs = file
            .as_ref()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        prefs.file = file;
        prefs
    }

    /// Settings that are never written anywhere.
    pub fn in_memory() -> Self {
        Prefs::default()
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(file, text);
        }
    }

    pub fn mode(&self) -> Mode {
        if self.theme == "light" {
            Mode::Light
        } else {
            Mode::Dark
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.theme = match mode {
            Mode::Light => "light",
            Mode::Dark => "dark",
        }
        .to_string();
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_round_trips_and_nothing_is_written_in_memory() {
        let mut prefs = Prefs::in_memory();
        assert_eq!(prefs.mode(), Mode::Dark);
        prefs.set_mode(Mode::Light);
        assert_eq!(prefs.mode(), Mode::Light);
        let text = serde_json::to_string(&prefs).unwrap();
        assert_eq!(text, r#"{"theme":"light"}"#);
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert_eq!(back.mode(), Mode::Light);
    }
}
