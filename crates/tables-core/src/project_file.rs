//! Project files: one `.tables` file per website.
//!
//! A `.tables` file is a package (see [`crate::package`]): a zip archive
//! whose `project.json` is an envelope (name, format version, times) around
//! the project data, next to the uploads and the history.
//!
//! The earlier versions wrote the envelope alone, as a `.json.cms` file with
//! its uploads in a folder beside it. Such files still open and save as they
//! are; see [`crate::legacy`] for the data inside them.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::legacy;
use crate::model::{now_millis, Millis, Project};
use crate::package;

/// The extension of a project file.
pub const PROJECT_EXTENSION: &str = ".tables";

/// The extension of the project files of the earlier versions: the JSON
/// alone, with the uploads in a folder beside it.
pub const LEGACY_EXTENSION: &str = ".json.cms";

/// Whether a file of this name is kept in the earlier, JSON-only form.
pub fn is_legacy_name(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    name.ends_with(".json") || name.ends_with(".cms")
}

/// The format version this code writes.
pub const FORMAT_VERSION: &str = "2.0.0";

/// A project together with the envelope it is stored in.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectFile {
    pub name: String,
    pub version: String,
    pub created_at: Millis,
    pub updated_at: Millis,
    pub data: Project,
}

/// The envelope as written to disk. Times were seconds in the Tauri version
/// and are milliseconds from format 2 on.
#[derive(Serialize, Deserialize)]
struct Envelope {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    created_at: u64,
    #[serde(default)]
    updated_at: u64,
    data: Value,
}

impl ProjectFile {
    /// Wraps a project in a new envelope.
    pub fn new(name: &str, data: Project) -> Self {
        let now = now_millis();
        ProjectFile {
            name: name.to_string(),
            version: FORMAT_VERSION.to_string(),
            created_at: now,
            updated_at: now,
            data,
        }
    }

    /// Reads a project file, whether a package or the JSON alone. A bare
    /// project (the data without the envelope) is accepted too, and named
    /// after the file.
    pub fn load(path: &Path) -> Result<Self> {
        if package::is_package(path) {
            let bytes = package::read(path, package::PROJECT)?.ok_or_else(|| Error::Package {
                path: path.to_path_buf(),
                message: format!("there is no {} in it", package::PROJECT),
            })?;
            let text = String::from_utf8_lossy(&bytes);
            return Self::parse(&text, &name_from_path(path)).map_err(|source| Error::Parse {
                path: path.to_path_buf(),
                source,
            });
        }
        Self::load_json(path, &name_from_path(path))
    }

    /// Reads the JSON of a project from a file of its own.
    pub fn load_json(path: &Path, fallback_name: &str) -> Result<Self> {
        let text = fs::read_to_string(path).map_err(|source| Error::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&text, fallback_name).map_err(|source| Error::Parse {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Parses the text of a project file. `fallback_name` names the project
    /// when the file does not.
    pub fn parse(text: &str, fallback_name: &str) -> serde_json::Result<Self> {
        let value: Value = serde_json::from_str(text)?;
        let is_envelope = value.get("data").is_some_and(Value::is_object);
        let envelope = if is_envelope {
            serde_json::from_value::<Envelope>(value)?
        } else {
            Envelope {
                name: String::new(),
                version: String::new(),
                created_at: 0,
                updated_at: 0,
                data: value,
            }
        };
        let from_seconds = !envelope.version.starts_with("2.");
        let scale = |time: u64| {
            if from_seconds {
                time.saturating_mul(1000)
            } else {
                time
            }
        };
        let mut data = envelope.data;
        legacy::migrate(&mut data);
        Ok(ProjectFile {
            name: if envelope.name.is_empty() {
                fallback_name.to_string()
            } else {
                envelope.name
            },
            version: FORMAT_VERSION.to_string(),
            created_at: scale(envelope.created_at),
            updated_at: scale(envelope.updated_at),
            data: serde_json::from_value(data)?,
        })
    }

    /// The text of the file, as it is written to disk.
    pub fn to_json(&self) -> Result<String> {
        let envelope = Envelope {
            name: self.name.clone(),
            version: FORMAT_VERSION.to_string(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            data: serde_json::to_value(&self.data)?,
        };
        let mut text = serde_json::to_string_pretty(&envelope)?;
        text.push('\n');
        Ok(text)
    }

    /// Writes the project and stamps the update time. A `.tables` file gets
    /// its `project.json` replaced and keeps its other entries; a file named
    /// in the earlier way is written as JSON alone. Either way the new file
    /// is written beside the target and renamed over it, so a crash
    /// mid-write cannot leave half a project.
    pub fn save(&mut self, path: &Path) -> Result<()> {
        if is_legacy_name(path) {
            return self.save_json(path);
        }
        self.updated_at = now_millis();
        package::replace(path, package::PROJECT, self.to_json()?.into_bytes())
    }

    /// Writes the JSON of the project to a file of its own and stamps the
    /// update time.
    pub fn save_json(&mut self, path: &Path) -> Result<()> {
        self.updated_at = now_millis();
        let text = self.to_json()?;
        let write_error = |source| Error::Write {
            path: path.to_path_buf(),
            source,
        };
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(write_error)?;
        }
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".tmp");
        let temporary = PathBuf::from(temporary);
        fs::write(&temporary, text).map_err(write_error)?;
        fs::rename(&temporary, path).map_err(|source| {
            let _ = fs::remove_file(&temporary);
            write_error(source)
        })
    }
}

/// The project name a file name stands for: `my-site.tables` is `my-site`.
pub fn name_from_path(path: &Path) -> String {
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project");
    let name = file
        .strip_suffix(PROJECT_EXTENSION)
        .or_else(|| file.strip_suffix(LEGACY_EXTENSION))
        .or_else(|| file.strip_suffix(".json"))
        .or_else(|| file.strip_suffix(".cms"))
        .unwrap_or(file);
    if name.is_empty() {
        "project".to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Page;

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["site.tables", "site.json.cms"] {
            let path = dir.path().join("nested").join(name);
            let mut file = ProjectFile::new("site", Project::starter("Site"));
            file.data.pages.push(Page::new("About", "about"));
            file.save(&path).unwrap();

            let loaded = ProjectFile::load(&path).unwrap();
            assert_eq!(loaded, file);
            assert_eq!(package::is_package(&path), name == "site.tables");
            let temporary = dir.path().join("nested").join(format!("{name}.tmp"));
            assert!(!temporary.exists());
        }
    }

    #[test]
    fn saving_a_package_keeps_its_uploads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("site.tables");
        package::replace(&path, "uploads/logo.svg", b"<svg/>".to_vec()).unwrap();
        let mut file = ProjectFile::new("site", Project::starter("Site"));
        file.save(&path).unwrap();
        file.data.pages.push(Page::new("About", "about"));
        file.save(&path).unwrap();

        assert_eq!(ProjectFile::load(&path).unwrap(), file);
        let logo = package::read(&path, "uploads/logo.svg").unwrap();
        assert_eq!(logo.unwrap(), b"<svg/>");
    }

    #[test]
    fn a_zip_without_a_project_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.tables");
        package::write(&path, Vec::new()).unwrap();
        let error = ProjectFile::load(&path).unwrap_err().to_string();
        assert!(error.contains("there is no project.json"), "{error}");
    }

    #[test]
    fn tauri_era_file_opens() {
        let text = r#"{
            "name": "old",
            "version": "1.0.0",
            "created_at": 1700000000,
            "updated_at": 1700000100,
            "data": {
                "pages": [{"id": "1", "name": "Home", "slug": "home",
                           "components": [{"component": "Slide", "fields": {}}]}],
                "pageGroups": [], "blogArticles": [], "catRows": [{"name": "Tom"}],
                "settings": {"siteName": "Old"}, "acl": {}, "extensions": {}
            }
        }"#;
        let file = ProjectFile::parse(text, "fallback").unwrap();
        assert_eq!(file.name, "old");
        assert_eq!(file.version, FORMAT_VERSION);
        assert_eq!(file.created_at, 1_700_000_000_000);
        assert_eq!(file.data.pages[0].title, "Home");
        assert_eq!(file.data.pages[0].sections[0].kind, "Slide");
        assert_eq!(file.data.table_rows("catRows").len(), 1);
    }

    #[test]
    fn bare_data_opens_and_takes_the_file_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bare.json.cms");
        fs::write(&path, r#"{"pages": [{"title": "Home", "slug": "home"}]}"#).unwrap();
        let file = ProjectFile::load(&path).unwrap();
        assert_eq!(file.name, "bare");
        assert_eq!(file.data.pages.len(), 1);
    }

    #[test]
    fn errors_name_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.json.cms");
        let error = ProjectFile::load(&missing).unwrap_err().to_string();
        assert!(error.contains("missing.json.cms"), "{error}");

        let broken = dir.path().join("broken.json.cms");
        fs::write(&broken, "{ not json").unwrap();
        let error = ProjectFile::load(&broken).unwrap_err().to_string();
        assert!(error.contains("not a TABLES project file"), "{error}");
    }

    #[test]
    fn names_from_paths() {
        assert_eq!(name_from_path(Path::new("/a/my-site.tables")), "my-site");
        assert_eq!(name_from_path(Path::new("/a/my-site.json.cms")), "my-site");
        assert_eq!(name_from_path(Path::new("x.json")), "x");
        assert_eq!(name_from_path(Path::new("plain")), "plain");
    }
}
