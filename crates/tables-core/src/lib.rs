//! TABLES CMS core.
//!
//! Everything in this crate is plain data and pure functions: the project
//! model, the operations that edit it, its history, reading and writing
//! project files, and the small helpers these need.
//! It does no networking and starts no processes, so the server, the command
//! line and the tests can all share it.

pub mod error;
pub mod history;
pub mod legacy;
pub mod mime;
pub mod model;
pub mod ops;
pub mod package;
pub mod project_file;
pub mod slug;

pub use error::{Error, Result};
pub use history::History;
pub use model::{
    BlogArticle, Footer, FooterColumn, FooterLink, Language, Page, PageGroup, PageTranslation,
    Project, Section, Seo, Settings, Theme, Upload,
};
pub use ops::{apply, Applied, Op, TargetKind};
pub use project_file::{is_legacy_name, ProjectFile, LEGACY_EXTENSION, PROJECT_EXTENSION};
pub use slug::slugify;
