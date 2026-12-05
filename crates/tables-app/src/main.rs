//! TABLES CMS: the editor, a native window.
//!
//! `tables-cms [project.json.cms]` opens a project, or the welcome screen
//! when none is named.
//!
//! For checks and documentation, the window can take a picture of itself
//! and quit: set `TABLES_SCREENSHOT` to where the picture goes, and
//! optionally `TABLES_PAGE` (a page's address), `TABLES_SELECT` (a section,
//! counted from 1), `TABLES_DEVICE`
//! (`desktop`, `tablet`, `phone`) and `TABLES_VIEW` (`blog`, `files`,
//! `tables`, `settings`, `history`, `review`).

// No console window behind the editor on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas;
mod editor;
mod inspector;
mod panels;
mod rich;
mod theme;

use std::path::PathBuf;

use eframe::egui;

use app::{App, Options};
use editor::{Device, View};

fn options() -> Options {
    let screenshot = std::env::var_os("TABLES_SCREENSHOT").map(PathBuf::from);
    Options {
        project: std::env::args_os().nth(1).map(PathBuf::from),
        select: std::env::var("TABLES_SELECT")
            .ok()
            .and_then(|n| n.parse().ok()),
        page: std::env::var("TABLES_PAGE").ok(),
        device: match std::env::var("TABLES_DEVICE").as_deref() {
            Ok("phone") => Some(Device::Phone),
            Ok("tablet") => Some(Device::Tablet),
            Ok("desktop") => Some(Device::Desktop),
            _ => None,
        },
        view: match std::env::var("TABLES_VIEW").as_deref() {
            Ok("blog") => Some(View::Blog),
            Ok("files") => Some(View::Files),
            Ok("tables") => Some(View::Tables),
            Ok("settings") => Some(View::Settings),
            Ok("history") => Some(View::History),
            Ok("review") => Some(View::Review),
            _ => None,
        },
        // A picture is taken in CI; it leaves no trace in the user's files.
        no_recent: screenshot.is_some(),
        screenshot,
    }
}

fn main() -> eframe::Result {
    let options = options();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TABLES CMS")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "TABLES CMS",
        native,
        Box::new(move |creation| {
            theme::install(&creation.egui_ctx);
            egui_extras::install_image_loaders(&creation.egui_ctx);
            Ok(Box::new(App::new(options)))
        }),
    )
}
