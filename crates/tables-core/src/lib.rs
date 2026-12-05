//! TABLES CMS core.
//!
//! Everything in this crate is plain data and pure functions: the project
//! model, reading and writing project files, and the small helpers both need.
//! It does no networking and starts no processes, so the server, the command
//! line and the tests can all share it.

pub mod error;
pub mod legacy;
pub mod mime;
pub mod model;
pub mod project_file;
pub mod slug;

pub use error::{Error, Result};
pub use model::{
    BlogArticle, Language, Page, PageGroup, PageTranslation, Project, Section, Seo, Settings,
    Upload,
};
pub use project_file::{ProjectFile, PROJECT_EXTENSION};
pub use slug::slugify;
