//! Makes the system open `.tables` files with this editor.
//!
//! The installers register the file type themselves: the msi on Windows,
//! the app bundle on macOS, the deb on Linux. This module covers the copies
//! no installer placed, such as an AppImage or a single program file, by
//! registering for the current user on start. It only ever touches the
//! user's own settings, and only when they do not name this program yet.

use std::path::Path;

/// The type a `.tables` file is known by.
pub const MIME_TYPE: &str = tables_core::package::MIME_TYPE;

/// Registers the file type for the current user where the system allows it.
/// Problems are not worth a message: the editor works without it.
pub fn register() {
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    // An AppImage runs from a mount that is gone afterwards; the image
    // itself is what has to be started.
    let program = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .unwrap_or(program);
    register_for(&program);
}

#[cfg(target_os = "linux")]
fn register_for(program: &Path) {
    let Some(data) = dirs::data_dir() else {
        return;
    };
    if linux::write(&data, program).unwrap_or(false) {
        linux::refresh(&data);
    }
}

#[cfg(target_os = "windows")]
fn register_for(program: &Path) {
    windows::register(program);
}

/// On macOS the file type belongs to the app bundle, which the dmg carries.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn register_for(_program: &Path) {}

#[cfg(any(target_os = "linux", test))]
mod linux {
    use std::fs;
    use std::io;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use super::MIME_TYPE;

    const DESKTOP: &str = "tables-cms.desktop";
    const ICON: &[u8] = include_bytes!("../packaging/icons/256x256.png");

    fn mime_xml() -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="{MIME_TYPE}">
    <comment>TABLES CMS project</comment>
    <sub-class-of type="application/zip"/>
    <glob pattern="*.tables" weight="80"/>
  </mime-type>
</mime-info>
"#
        )
    }

    /// The program as the `Exec` line of a desktop entry takes it.
    fn quoted(program: &Path) -> String {
        let mut quoted = String::from("\"");
        for c in program.to_string_lossy().chars() {
            match c {
                '"' | '`' | '$' | '\\' => {
                    quoted.push('\\');
                    quoted.push(c);
                }
                '%' => quoted.push_str("%%"),
                _ => quoted.push(c),
            }
        }
        quoted.push('"');
        quoted
    }

    fn desktop_entry(program: &Path) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=TABLES CMS\n\
             Comment=A visual editor for static websites\n\
             Exec={} %f\nIcon=tables-cms\nTerminal=false\n\
             Categories=Development;WebDevelopment;\nMimeType={MIME_TYPE};\n",
            quoted(program)
        )
    }

    fn put(path: &Path, content: &[u8]) -> io::Result<bool> {
        if fs::read(path).is_ok_and(|current| current == content) {
            return Ok(false);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)?;
        Ok(true)
    }

    /// Writes the file type, the desktop entry and the icon under the user's
    /// data folder. Says whether anything changed.
    pub fn write(data: &Path, program: &Path) -> io::Result<bool> {
        let mut changed = put(
            &data.join("mime/packages/tables-cms.xml"),
            mime_xml().as_bytes(),
        )?;
        // An installed copy brings its own entry; a second one would only
        // show the editor twice in the menu.
        let installed = program.starts_with("/usr") || program.starts_with("/opt");
        if !installed {
            changed |= put(
                &data.join("applications").join(DESKTOP),
                desktop_entry(program).as_bytes(),
            )?;
            changed |= put(
                &data.join("icons/hicolor/256x256/apps/tables-cms.png"),
                ICON,
            )?;
        }
        Ok(changed)
    }

    /// Tells the desktop about what [`write`] wrote. Each tool is optional.
    pub fn refresh(data: &Path) {
        let run = |program: &str, args: &[&std::ffi::OsStr]| {
            let _ = Command::new(program)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        };
        run("update-mime-database", &[data.join("mime").as_os_str()]);
        if data.join("applications").join(DESKTOP).is_file() {
            run(
                "update-desktop-database",
                &[data.join("applications").as_os_str()],
            );
            run(
                "xdg-mime",
                &["default".as_ref(), DESKTOP.as_ref(), MIME_TYPE.as_ref()],
            );
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_file_type_is_written_once_for_a_loose_program() {
            let data = tempfile::tempdir().unwrap();
            let program = Path::new("/home/me/My Apps/TABLES 100%.AppImage");
            assert!(write(data.path(), program).unwrap());
            let xml = fs::read_to_string(data.path().join("mime/packages/tables-cms.xml"));
            assert!(xml.unwrap().contains(r#"<glob pattern="*.tables""#));
            let entry = fs::read_to_string(data.path().join("applications/tables-cms.desktop"));
            let entry = entry.unwrap();
            assert!(
                entry.contains("Exec=\"/home/me/My Apps/TABLES 100%%.AppImage\" %f\n"),
                "{entry}"
            );
            assert!(entry.contains("MimeType=application/vnd.tables-cms.project+zip;"));
            assert!(data
                .path()
                .join("icons/hicolor/256x256/apps/tables-cms.png")
                .is_file());
            // Nothing to do the second time.
            assert!(!write(data.path(), program).unwrap());
        }

        #[test]
        fn an_installed_copy_only_adds_the_file_type() {
            let data = tempfile::tempdir().unwrap();
            assert!(write(data.path(), Path::new("/usr/bin/tables-cms")).unwrap());
            assert!(data.path().join("mime/packages/tables-cms.xml").is_file());
            assert!(!data.path().join("applications").exists());
        }
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};

    /// Keeps a console window from flashing up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CLASS: &str = r"HKCU\Software\Classes\TablesCMS.Project";
    const EXTENSION: &str = r"HKCU\Software\Classes\.tables";

    fn reg(args: &[&str]) -> Option<String> {
        let output = Command::new("reg.exe")
            .args(args)
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).to_string())
    }

    /// Registers `.tables` for the current user, unless the registry names
    /// this program for it already.
    pub fn register(program: &Path) {
        let program = program.display().to_string();
        let command = format!("\"{program}\" \"%1\"");
        let open = format!(r"{CLASS}\shell\open\command");
        if reg(&["query", &open, "/ve"]).is_some_and(|current| current.contains(&command)) {
            return;
        }
        let icon = format!("\"{program}\",0");
        let _ = reg(&["add", CLASS, "/ve", "/d", "TABLES CMS project", "/f"]);
        let _ = reg(&[
            "add",
            &format!(r"{CLASS}\DefaultIcon"),
            "/ve",
            "/d",
            &icon,
            "/f",
        ]);
        let _ = reg(&["add", &open, "/ve", "/d", &command, "/f"]);
        let _ = reg(&["add", EXTENSION, "/ve", "/d", "TablesCMS.Project", "/f"]);
        let _ = reg(&[
            "add",
            EXTENSION,
            "/v",
            "Content Type",
            "/d",
            super::MIME_TYPE,
            "/f",
        ]);
    }
}
