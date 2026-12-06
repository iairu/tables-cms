//! TABLES CMS: the editor, a native window.
//!
//! `tables-cms [project.tables]` opens a project, or the welcome screen
//! when none is named.
//!
//! For checks and documentation, the window can take a picture of itself
//! and quit: set `TABLES_SCREENSHOT` to where the picture goes, and
//! optionally `TABLES_PAGE` (a page's address), `TABLES_SELECT` (a section,
//! counted from 1), `TABLES_THEME` (`dark`, `light`), `TABLES_DEVICE`
//! (`desktop`, `tablet`, `phone`) and `TABLES_VIEW` (`blog`, `files`,
//! `tables`, `settings`, `history`, `review`), `TABLES_DIALOG` (`software`,
//! `project`, `about`) and `TABLES_PUBLISHING` (a share from 0 to 100: the
//! publishing bar standing still there; nothing is sent anywhere) and
//! `TABLES_ASSISTANT` (`sample` for a sample conversation in the assistant
//! pane, `hidden` to put the pane away).

// No console window behind the editor on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assist;
mod associate;
mod canvas;
mod editor;
mod inspector;
mod panels;
mod prefs;
mod publish;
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
        theme: match std::env::var("TABLES_THEME").as_deref() {
            Ok("light") => Some(theme::Mode::Light),
            Ok("dark") => Some(theme::Mode::Dark),
            _ => None,
        },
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
        publishing: std::env::var("TABLES_PUBLISHING")
            .ok()
            .and_then(|share| share.parse().ok()),
        dialog: std::env::var("TABLES_DIALOG").ok(),
        assistant: std::env::var("TABLES_ASSISTANT").ok(),
        no_recent: screenshot.is_some(),
        screenshot,
    }
}

fn main() -> eframe::Result {
    let options = options();
    // A release copy makes sure .tables files open with it. Taking a
    // picture for the documentation changes nothing on the machine.
    if !cfg!(debug_assertions) && options.screenshot.is_none() {
        associate::register();
    }
    // The header of the editor is the title bar: it moves the window and
    // holds the minimise, maximise and close buttons.
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("TABLES CMS")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([960.0, 600.0])
        .with_decorations(false);
    if let Some(icon) = theme::window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "TABLES CMS",
        native,
        Box::new(move |creation| {
            theme::install(&creation.egui_ctx);
            egui_extras::install_image_loaders(&creation.egui_ctx);
            let app = App::new(options);
            theme::set_mode(&creation.egui_ctx, app.mode());
            Ok(Box::new(app))
        }),
    )
}
