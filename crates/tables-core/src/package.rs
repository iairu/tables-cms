//! The `.tables` package: one file that holds a whole project.
//!
//! A package is a zip archive under its own extension, so a developer can
//! rename it to `.zip` and take everything out with any tool:
//!
//! ```text
//! mimetype          application/vnd.tables-cms.project+zip, stored first
//! project.json      the project being edited (the draft)
//! published.json    the project as last published, once there is one
//! history.json      earlier states of pages and articles
//! uploads/          the uploaded files, under the names the pages use
//! ```
//!
//! Only these names are read. Anything else in an archive is ignored, so a
//! crafted package cannot write outside the folder it is unpacked into.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{Error, Result};

/// What the first entry of a package says it is.
pub const MIME_TYPE: &str = "application/vnd.tables-cms.project+zip";
/// The entry that holds the project.
pub const PROJECT: &str = "project.json";
/// The entry that holds the project as last published.
pub const PUBLISHED: &str = "published.json";
/// The entry that holds the history.
pub const HISTORY: &str = "history.json";
/// The folder of the uploaded files.
pub const UPLOADS: &str = "uploads/";

const MIMETYPE_ENTRY: &str = "mimetype";

/// Where the content of an entry comes from.
pub enum Source {
    Bytes(Vec<u8>),
    File(PathBuf),
}

/// Whether the file at `path` is a package, judged by its first bytes.
pub fn is_package(path: &Path) -> bool {
    let mut start = [0u8; 4];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok()
        && start == *b"PK\x03\x04"
}

/// Whether `name` is an entry a package may hold: one of the three
/// documents, or a plain file name under `uploads/`.
pub fn is_entry(name: &str) -> bool {
    match name.strip_prefix(UPLOADS) {
        Some(file) => {
            !file.is_empty()
                && !file.starts_with('.')
                && !file.contains(['/', '\\', ':'])
                && !file.chars().any(char::is_control)
        }
        None => [PROJECT, PUBLISHED, HISTORY].contains(&name),
    }
}

fn broken(path: &Path, error: impl std::fmt::Display) -> Error {
    Error::Package {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}

fn open(path: &Path) -> Result<ZipArchive<File>> {
    let file = File::open(path).map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })?;
    ZipArchive::new(file).map_err(|error| broken(path, error))
}

/// The names of the entries a package holds, without the ones it may not.
pub fn names(path: &Path) -> Result<Vec<String>> {
    let archive = open(path)?;
    let mut names: Vec<String> = archive
        .file_names()
        .filter_map(|name| name.ok())
        .filter(|name| is_entry(name))
        .map(|name| name.to_string())
        .collect();
    names.sort();
    Ok(names)
}

/// The content of one entry; `None` when the package has no such entry.
pub fn read(path: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    let mut archive = open(path)?;
    let mut entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(broken(path, error)),
    };
    let mut content = Vec::new();
    entry
        .read_to_end(&mut content)
        .map_err(|error| broken(path, error))?;
    Ok(Some(content))
}

/// Unpacks a package into a folder, which is created when missing. Entries
/// keep their names, so the uploads land in `uploads/` inside it.
pub fn unpack(path: &Path, dir: &Path) -> Result<()> {
    let write_error = |target: &Path| {
        let target = target.to_path_buf();
        move |source| Error::Write {
            path: target,
            source,
        }
    };
    let mut archive = open(path)?;
    fs::create_dir_all(dir.join(UPLOADS)).map_err(write_error(dir))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| broken(path, error))?;
        let Ok(name) = entry.name().map(|name| name.to_string()) else {
            continue;
        };
        if !is_entry(&name) || entry.is_dir() {
            continue;
        }
        let target = dir.join(&name);
        let mut file = File::create(&target).map_err(write_error(&target))?;
        io::copy(&mut entry, &mut file).map_err(|error| broken(path, error))?;
    }
    Ok(())
}

/// Files that are compressed already; deflating them again only costs time.
fn is_compressed(name: &str) -> bool {
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "jpg"
            | "jpeg"
            | "png"
            | "gif"
            | "webp"
            | "avif"
            | "mp4"
            | "webm"
            | "mov"
            | "mp3"
            | "ogg"
            | "m4a"
            | "woff"
            | "woff2"
            | "zip"
            | "gz"
            | "pdf"
    )
}

/// Writes a package with the given entries. The archive is written beside
/// the target first and then renamed over it, so a crash mid-write cannot
/// leave half a project. Entries a package may not hold are refused.
pub fn write(path: &Path, entries: Vec<(String, Source)>) -> Result<()> {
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

    let result = (|| -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut archive = ZipWriter::new(File::create(&temporary)?);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        archive.start_file(MIMETYPE_ENTRY, stored)?;
        archive.write_all(MIME_TYPE.as_bytes())?;
        for (name, source) in entries {
            if !is_entry(&name) {
                return Err(format!("a package cannot hold an entry named {name}").into());
            }
            let options = if is_compressed(&name) {
                stored
            } else {
                deflated
            };
            archive.start_file(name, options.large_file(true))?;
            match source {
                Source::Bytes(bytes) => archive.write_all(&bytes)?,
                Source::File(file) => {
                    io::copy(&mut File::open(file)?, &mut archive)?;
                }
            }
        }
        archive.finish()?.sync_all()?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(broken(path, error));
    }
    fs::rename(&temporary, path).map_err(|source| {
        let _ = fs::remove_file(&temporary);
        write_error(source)
    })
}

/// Replaces one entry of a package and keeps the others. The package is
/// created when there is none yet.
pub fn replace(path: &Path, name: &str, content: Vec<u8>) -> Result<()> {
    let mut entries = Vec::new();
    if path.exists() {
        for other in names(path)? {
            if other != name {
                if let Some(bytes) = read(path, &other)? {
                    entries.push((other, Source::Bytes(bytes)));
                }
            }
        }
    }
    entries.insert(0, (name.to_string(), Source::Bytes(content)));
    write(path, entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_is_a_zip_with_the_project_and_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("site.tables");
        let photo = dir.path().join("photo.jpg");
        fs::write(&photo, b"not really a photo").unwrap();
        write(
            &path,
            vec![
                (PROJECT.into(), Source::Bytes(b"{}".to_vec())),
                ("uploads/photo.jpg".into(), Source::File(photo)),
            ],
        )
        .unwrap();

        assert!(is_package(&path));
        assert!(!dir.path().join("site.tables.tmp").exists());
        assert_eq!(names(&path).unwrap(), [PROJECT, "uploads/photo.jpg"]);
        assert_eq!(read(&path, PROJECT).unwrap().unwrap(), b"{}");
        assert_eq!(read(&path, HISTORY).unwrap(), None);

        // Any zip tool reads it: the first entry says what the file is.
        let mut archive = ZipArchive::new(File::open(&path).unwrap()).unwrap();
        let mut first = archive.by_index(0).unwrap();
        assert_eq!(first.name().unwrap(), "mimetype");
        let mut said = String::new();
        first.read_to_string(&mut said).unwrap();
        assert_eq!(said, MIME_TYPE);
    }

    #[test]
    fn replacing_an_entry_keeps_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("site.tables");
        replace(&path, "uploads/a.txt", b"a".to_vec()).unwrap();
        replace(&path, PROJECT, b"1".to_vec()).unwrap();
        replace(&path, PROJECT, b"2".to_vec()).unwrap();
        assert_eq!(read(&path, PROJECT).unwrap().unwrap(), b"2");
        assert_eq!(read(&path, "uploads/a.txt").unwrap().unwrap(), b"a");
    }

    #[test]
    fn unpacking_never_leaves_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crafted.tables");
        let mut archive = ZipWriter::new(File::create(&path).unwrap());
        let options = SimpleFileOptions::default();
        for name in [
            "project.json",
            "uploads/ok.txt",
            "../escaped.txt",
            "uploads/../escaped.txt",
            "uploads/deep/er.txt",
            "uploads/.hidden",
            "/absolute.txt",
            "other.txt",
        ] {
            archive.start_file(name, options).unwrap();
            archive.write_all(b"x").unwrap();
        }
        archive.finish().unwrap();

        let out = dir.path().join("out").join("inner");
        unpack(&path, &out).unwrap();
        assert!(out.join("project.json").is_file());
        assert!(out.join("uploads/ok.txt").is_file());
        assert!(!dir.path().join("out/escaped.txt").exists());
        assert!(!out.join("escaped.txt").exists());
        assert!(!out.join("other.txt").exists());
        assert!(!out.join("uploads/deep").exists());
        assert!(!out.join("uploads/.hidden").exists());
        assert_eq!(fs::read_dir(out.join("uploads")).unwrap().count(), 1);
    }

    #[test]
    fn entry_names() {
        assert!(is_entry("project.json"));
        assert!(is_entry("uploads/photo.jpg"));
        assert!(!is_entry("mimetype"));
        assert!(!is_entry("uploads/"));
        assert!(!is_entry("uploads/a/b"));
        assert!(!is_entry("uploads/..\\b"));
        assert!(!is_entry("uploads/C:evil"));
    }
}
