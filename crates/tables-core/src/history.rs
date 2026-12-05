//! The history of pages and articles.
//!
//! Before a page or an article changes, the editor records how it looked.
//! Any recorded state can be brought back, and bringing one back is itself
//! recorded, so nothing is lost by a restore either. The history keeps the
//! most recent [`LIMIT`] states.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::model::{new_id, now_millis, BlogArticle, Millis, Page, Project};
use crate::ops::TargetKind;

/// How many states the history keeps.
pub const LIMIT: usize = 100;

/// A page or an article as it was at some point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub timestamp: Millis,
    /// What happened next: "Changed TitleSlide in Home".
    pub label: String,
    pub kind: TargetKind,
    /// The id of the page or article.
    pub target: String,
    /// Its title at the time, for lists.
    pub title: String,
    /// The page or article before the change. `null` when it did not exist
    /// yet, which is what a restore of that entry brings back: nothing.
    pub data: Value,
}

/// The recorded states, newest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct History {
    pub entries: Vec<Entry>,
}

impl History {
    /// Records how the target of a change looks in `before`, the project as
    /// it was just before the change. Site-wide changes are not recorded.
    pub fn record(&mut self, before: &Project, kind: TargetKind, target: &str, label: &str) {
        let (title, data) = match kind {
            TargetKind::Page => match before.page(target) {
                Some(page) => (
                    page.title.clone(),
                    serde_json::to_value(page).unwrap_or_default(),
                ),
                None => (String::new(), Value::Null),
            },
            TargetKind::Article => match before.blog_articles.iter().find(|a| a.id == target) {
                Some(article) => (
                    article.title.clone(),
                    serde_json::to_value(article).unwrap_or_default(),
                ),
                None => (String::new(), Value::Null),
            },
            TargetKind::Group | TargetKind::Site => return,
        };
        self.entries.insert(
            0,
            Entry {
                id: new_id(),
                timestamp: now_millis(),
                label: label.to_string(),
                kind,
                target: target.to_string(),
                title,
                data,
            },
        );
        self.entries.truncate(LIMIT);
    }

    /// Puts a page or an article back the way an entry recorded it, and
    /// records the state this replaces. A page or article that has since been
    /// deleted comes back at the end of its list.
    pub fn restore(&mut self, project: &mut Project, entry_id: &str) -> Result<String> {
        let Some(entry) = self.entries.iter().find(|e| e.id == entry_id).cloned() else {
            return Err(Error::Invalid(
                "That history entry no longer exists.".into(),
            ));
        };
        let before = project.clone();
        let label = match entry.kind {
            TargetKind::Page => {
                let position = project.pages.iter().position(|p| p.id == entry.target);
                if entry.data.is_null() {
                    let Some(position) = position else {
                        return Err(Error::Invalid("The page is already gone.".into()));
                    };
                    let page = project.pages.remove(position);
                    format!("Restored: removed page {}", page.title)
                } else {
                    let page: Page = serde_json::from_value(entry.data.clone())?;
                    let label = format!("Restored page {}", page.title);
                    match position {
                        Some(position) => project.pages[position] = page,
                        None => project.pages.push(page),
                    }
                    label
                }
            }
            TargetKind::Article => {
                let position = project
                    .blog_articles
                    .iter()
                    .position(|a| a.id == entry.target);
                if entry.data.is_null() {
                    let Some(position) = position else {
                        return Err(Error::Invalid("The article is already gone.".into()));
                    };
                    let article = project.blog_articles.remove(position);
                    format!("Restored: removed article {}", article.title)
                } else {
                    let article: BlogArticle = serde_json::from_value(entry.data.clone())?;
                    let label = format!("Restored article {}", article.title);
                    match position {
                        Some(position) => project.blog_articles[position] = article,
                        None => project.blog_articles.push(article),
                    }
                    label
                }
            }
            TargetKind::Group | TargetKind::Site => {
                return Err(Error::Invalid(
                    "Only pages and articles can be restored.".into(),
                ));
            }
        };
        self.record(&before, entry.kind, &entry.target, &label);
        Ok(label)
    }

    /// The entries of one page or article, newest first.
    pub fn of<'a>(&'a self, target: &'a str) -> impl Iterator<Item = &'a Entry> {
        self.entries.iter().filter(move |e| e.target == target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{apply, Op};
    use serde_json::json;

    /// Applies an op the way the editor does: record first, then change.
    fn edit(project: &mut Project, history: &mut History, op: Op) -> String {
        let before = project.clone();
        let applied = apply(project, op).unwrap();
        history.record(&before, applied.kind, &applied.target, &applied.label);
        applied.created.unwrap_or(applied.target)
    }

    #[test]
    fn restore_brings_back_an_earlier_page() {
        let mut project = Project::starter("Site");
        let mut history = History::default();
        let page = project.pages[0].id.clone();
        edit(
            &mut project,
            &mut history,
            Op::UpdatePage {
                id: page.clone(),
                patch: json!({"title": "Welcome"}).as_object().unwrap().clone(),
            },
        );
        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].title, "Home");
        assert_eq!(history.entries[0].label, "Changed page Welcome");

        let entry = history.entries[0].id.clone();
        let label = history.restore(&mut project, &entry).unwrap();
        assert_eq!(label, "Restored page Home");
        assert_eq!(project.pages[0].title, "Home");
        assert_eq!(history.entries.len(), 2, "the restore is recorded too");
        assert_eq!(history.entries[0].title, "Welcome");

        // And so the restore can be taken back.
        let entry = history.entries[0].id.clone();
        history.restore(&mut project, &entry).unwrap();
        assert_eq!(project.pages[0].title, "Welcome");
    }

    #[test]
    fn restore_brings_back_a_deleted_page_and_undoes_a_creation() {
        let mut project = Project::starter("Site");
        let mut history = History::default();
        let about = edit(
            &mut project,
            &mut history,
            Op::AddPage {
                title: "About".into(),
                slug: None,
                index: None,
            },
        );
        let created_entry = history.entries[0].id.clone();
        assert!(history.entries[0].data.is_null());

        edit(
            &mut project,
            &mut history,
            Op::DeletePage { id: about.clone() },
        );
        assert!(project.page(&about).is_none());
        let deleted_entry = history.entries[0].id.clone();
        history.restore(&mut project, &deleted_entry).unwrap();
        assert_eq!(project.page(&about).unwrap().title, "About");

        history.restore(&mut project, &created_entry).unwrap();
        assert!(project.page(&about).is_none());
        assert!(
            history.restore(&mut project, &created_entry).is_err(),
            "already gone"
        );
        assert!(history.restore(&mut project, "nope").is_err());
    }

    #[test]
    fn articles_are_recorded_and_site_changes_are_not() {
        let mut project = Project::starter("Site");
        let mut history = History::default();
        let article = edit(
            &mut project,
            &mut history,
            Op::AddArticle {
                title: "Post".into(),
            },
        );
        edit(
            &mut project,
            &mut history,
            Op::UpdateArticle {
                id: article.clone(),
                patch: json!({"content": "Text"}).as_object().unwrap().clone(),
            },
        );
        edit(
            &mut project,
            &mut history,
            Op::SetExtension {
                key: "x".into(),
                enabled: true,
            },
        );
        edit(
            &mut project,
            &mut history,
            Op::AddGroup { name: "G".into() },
        );
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.of(&article).count(), 2);

        let entry = history.entries[0].id.clone();
        history.restore(&mut project, &entry).unwrap();
        assert_eq!(project.blog_articles[0].content, "");
    }

    #[test]
    fn the_history_is_capped() {
        let mut project = Project::starter("Site");
        let mut history = History::default();
        let page = project.pages[0].id.clone();
        for n in 0..LIMIT + 20 {
            edit(
                &mut project,
                &mut history,
                Op::UpdatePage {
                    id: page.clone(),
                    patch: json!({"title": format!("T{n}")})
                        .as_object()
                        .unwrap()
                        .clone(),
                },
            );
        }
        assert_eq!(history.entries.len(), LIMIT);
        assert_eq!(history.entries[0].title, format!("T{}", LIMIT + 18));
    }

    #[test]
    fn history_round_trips_as_a_plain_list() {
        let mut project = Project::starter("Site");
        let mut history = History::default();
        edit(
            &mut project,
            &mut history,
            Op::AddPage {
                title: "A".into(),
                slug: None,
                index: None,
            },
        );
        let text = serde_json::to_string(&history).unwrap();
        assert!(text.starts_with('['));
        assert_eq!(serde_json::from_str::<History>(&text).unwrap(), history);
    }
}
