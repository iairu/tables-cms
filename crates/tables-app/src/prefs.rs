//! What the software remembers for the person using it, across projects:
//! kept in the user's configuration folder, never in a project file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::Mode;

/// The software's own settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// `light`, or anything else for dark.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub theme: String,
    /// The Vercel API token used for every site that has none of its own.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vercel_token: String,
    /// The Vercel team the token publishes to; empty for a personal account.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vercel_team: String,
    /// Where Ollama listens, for the assistant; empty to look for it on
    /// this computer and in WSL.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ollama_address: String,
    /// The model the assistant uses; empty to pick one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ollama_model: String,
    /// Whether the assistant pane is put away. It shows unless hidden.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub assistant_hidden: bool,
    /// What is remembered for single sites, by the path of the project file.
    /// A token is a secret: it stays here and never goes into a project file.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sites: BTreeMap<String, SitePrefs>,
    /// Where the settings are kept; nowhere for a test or a screenshot run.
    #[serde(skip)]
    file: Option<PathBuf>,
}

/// What is remembered for one site.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SitePrefs {
    /// A token for this site alone. It wins over the software's token.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vercel_token: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vercel_team: String,
}

impl SitePrefs {
    pub fn is_empty(&self) -> bool {
        self.vercel_token.trim().is_empty() && self.vercel_team.trim().is_empty()
    }
}

/// Whose token a site is published with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenSource {
    Site,
    Software,
}

/// What a deployment signs in with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    pub token: String,
    pub team: String,
    pub source: TokenSource,
}

fn site_key(project: &Path) -> String {
    project
        .canonicalize()
        .unwrap_or_else(|_| project.to_path_buf())
        .display()
        .to_string()
}

impl Prefs {
    /// What is remembered for the site kept in `project`.
    pub fn site(&self, project: &Path) -> SitePrefs {
        self.sites
            .get(&site_key(project))
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_site(&mut self, project: &Path, site: SitePrefs) {
        let key = site_key(project);
        if site.is_empty() {
            self.sites.remove(&key);
        } else {
            self.sites.insert(key, site);
        }
    }

    /// The token to publish `project` with: the site's own if it has one,
    /// else the software's, else none. The team comes with its token.
    pub fn credentials(&self, project: &Path) -> Option<Credentials> {
        let site = self.site(project);
        if !site.vercel_token.trim().is_empty() {
            return Some(Credentials {
                token: site.vercel_token.trim().to_string(),
                team: site.vercel_team.trim().to_string(),
                source: TokenSource::Site,
            });
        }
        if !self.vercel_token.trim().is_empty() {
            return Some(Credentials {
                token: self.vercel_token.trim().to_string(),
                team: self.vercel_team.trim().to_string(),
                source: TokenSource::Software,
            });
        }
        None
    }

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
            // The file can hold tokens: nobody else on the computer reads it.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
            }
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

    #[test]
    fn a_site_token_wins_over_the_software_token() {
        let project = Path::new("/sites/one.json.cms");
        let mut prefs = Prefs::in_memory();
        assert_eq!(prefs.credentials(project), None);

        prefs.vercel_token = " software ".into();
        prefs.vercel_team = "team_a".into();
        let found = prefs.credentials(project).unwrap();
        assert_eq!(
            (found.token.as_str(), found.team.as_str(), found.source),
            ("software", "team_a", TokenSource::Software)
        );

        prefs.set_site(
            project,
            SitePrefs {
                vercel_token: "site".into(),
                vercel_team: String::new(),
            },
        );
        let found = prefs.credentials(project).unwrap();
        assert_eq!(
            (found.token.as_str(), found.team.as_str(), found.source),
            ("site", "", TokenSource::Site)
        );
        // Another site still goes out with the software's token.
        let other = prefs.credentials(Path::new("/sites/two.json.cms")).unwrap();
        assert_eq!(other.source, TokenSource::Software);

        // Emptied, the site's entry is forgotten and the software takes over.
        prefs.set_site(project, SitePrefs::default());
        assert!(prefs.sites.is_empty());
        assert_eq!(
            prefs.credentials(project).unwrap().source,
            TokenSource::Software
        );
        prefs.vercel_token.clear();
        assert_eq!(prefs.credentials(project), None);
    }
}
