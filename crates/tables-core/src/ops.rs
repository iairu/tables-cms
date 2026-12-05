//! Edit operations.
//!
//! Every change the editor makes to a project is one [`Op`]: add a page, move
//! a section, change a setting. Operations are plain data (they arrive as
//! JSON), are applied by [`apply`], and either change the project and say what
//! they did, or leave it untouched and say why not. Keeping the editing rules
//! here, away from any user interface, means the editor, the command line and
//! later tools all change projects the same way.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::model::{
    new_id, now_millis, BlogArticle, Page, PageGroup, PageTranslation, Project, Section, Seo,
};
use crate::slug::slugify;

/// One change to a project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Op {
    /// Adds an empty page. The slug is made from the title when left out.
    AddPage {
        title: String,
        #[serde(default)]
        slug: Option<String>,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Changes fields of a page: `title`, `slug`, `seo`, `groups`,
    /// `showInMenu`. A field set to `null` is reset.
    UpdatePage {
        id: String,
        patch: Map<String, Value>,
    },
    /// Copies a page, sections and all, under a new slug.
    DuplicatePage {
        id: String,
    },
    MovePage {
        id: String,
        index: usize,
    },
    DeletePage {
        id: String,
    },

    /// Adds a section to a page, at `index` or at the end. With `lang`, the
    /// section goes into that language's own content.
    AddSection {
        page: String,
        #[serde(default)]
        lang: Option<String>,
        kind: String,
        #[serde(default)]
        fields: Map<String, Value>,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Sets fields of a section. A field set to `null` is removed.
    UpdateSection {
        page: String,
        #[serde(default)]
        lang: Option<String>,
        section: String,
        fields: Map<String, Value>,
    },
    MoveSection {
        page: String,
        #[serde(default)]
        lang: Option<String>,
        section: String,
        index: usize,
    },
    DuplicateSection {
        page: String,
        #[serde(default)]
        lang: Option<String>,
        section: String,
    },
    DeleteSection {
        page: String,
        #[serde(default)]
        lang: Option<String>,
        section: String,
    },

    /// Sets what a page overrides in one language. `copySections` gives the
    /// language its own copy of the page's sections, to be changed freely.
    SetPageTranslation {
        page: String,
        lang: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        seo: Option<Seo>,
        #[serde(default)]
        copy_sections: bool,
    },
    /// Drops a language's overrides, so the page falls back to its own text.
    RemovePageTranslation {
        page: String,
        lang: String,
    },

    AddArticle {
        title: String,
    },
    /// Changes fields of an article. A field set to `null` is reset.
    UpdateArticle {
        id: String,
        patch: Map<String, Value>,
    },
    DeleteArticle {
        id: String,
    },

    AddGroup {
        name: String,
    },
    /// Changes fields of a page group. A field set to `null` is reset.
    UpdateGroup {
        id: String,
        patch: Map<String, Value>,
    },
    DeleteGroup {
        id: String,
    },

    /// Changes site settings. A setting set to `null` is reset.
    UpdateSettings {
        patch: Map<String, Value>,
    },
    SetExtension {
        key: String,
        enabled: bool,
    },
    /// Replaces the rows of an extension data table.
    SetTable {
        key: String,
        rows: Vec<Value>,
    },
    SetAcl {
        acl: Value,
    },
}

/// What kind of thing an operation changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TargetKind {
    Page,
    Article,
    Group,
    Site,
}

/// The outcome of an applied operation.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    /// A short description for the history: "Moved section in Home".
    pub label: String,
    pub kind: TargetKind,
    /// The id of the page, article or group that changed; empty for the site.
    pub target: String,
    /// The id of what the operation created, if it created something.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
}

impl Applied {
    fn new(kind: TargetKind, target: &str, label: String) -> Self {
        Applied {
            label,
            kind,
            target: target.to_string(),
            created: None,
        }
    }

    fn created(mut self, id: &str) -> Self {
        self.created = Some(id.to_string());
        self
    }
}

fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(message.into()))
}

/// Applies an operation. On an error the project is left as it was.
pub fn apply(project: &mut Project, op: Op) -> Result<Applied> {
    let mut draft = project.clone();
    let applied = apply_in_place(&mut draft, op)?;
    *project = draft;
    Ok(applied)
}

fn apply_in_place(project: &mut Project, op: Op) -> Result<Applied> {
    let now = now_millis();
    match op {
        Op::AddPage { title, slug, index } => {
            let title = non_empty(&title, "The page needs a title.")?;
            let wanted = slug.as_deref().map(slugify).filter(|s| !s.is_empty());
            let slug = unique_page_slug(project, &wanted.unwrap_or_else(|| slugify(&title)), None);
            let page = Page::new(&title, &slug);
            let id = page.id.clone();
            let at = index
                .unwrap_or(project.pages.len())
                .min(project.pages.len());
            project.pages.insert(at, page);
            Ok(Applied::new(TargetKind::Page, &id, format!("Added page {title}")).created(&id))
        }
        Op::UpdatePage { id, patch } => {
            reject_keys(
                &patch,
                &["id", "sections", "translations", "createdAt", "updatedAt"],
            )?;
            let position = page_position(project, &id)?;
            let mut page: Page = patched(&project.pages[position], patch)?;
            page.title = non_empty(&page.title, "The page needs a title.")?;
            let slug = slugify(&page.slug);
            if slug.is_empty() {
                return invalid("The page needs a slug.");
            }
            page.slug = unique_page_slug(project, &slug, Some(&id));
            page.groups
                .retain(|group| project.page_groups.iter().any(|g| &g.id == group));
            // A page sits under another page only when that keeps the tree a
            // tree: the parent exists and is not the page itself or below it.
            let mut above = page.parent.clone();
            let mut steps = 0;
            while !above.is_empty() {
                steps += 1;
                match project.page(&above) {
                    Some(parent) if parent.id != id && steps <= project.pages.len() => {
                        above = parent.parent.clone();
                    }
                    _ => {
                        page.parent.clear();
                        break;
                    }
                }
            }
            page.updated_at = now;
            let label = format!("Changed page {}", page.title);
            project.pages[position] = page;
            Ok(Applied::new(TargetKind::Page, &id, label))
        }
        Op::DuplicatePage { id } => {
            let position = page_position(project, &id)?;
            let mut copy = project.pages[position].clone();
            copy.id = new_id();
            copy.title = format!("{} (copy)", copy.title);
            copy.slug = unique_page_slug(project, &format!("{}-copy", copy.slug), None);
            copy.created_at = now;
            copy.updated_at = now;
            for section in &mut copy.sections {
                section.id = new_id();
            }
            for translation in copy.translations.values_mut() {
                for section in translation.sections.iter_mut().flatten() {
                    section.id = new_id();
                }
            }
            let new = copy.id.clone();
            let label = format!("Duplicated page {}", project.pages[position].title);
            project.pages.insert(position + 1, copy);
            Ok(Applied::new(TargetKind::Page, &new, label).created(&new))
        }
        Op::MovePage { id, index } => {
            let position = page_position(project, &id)?;
            let page = project.pages.remove(position);
            let label = format!("Moved page {}", page.title);
            project.pages.insert(index.min(project.pages.len()), page);
            Ok(Applied::new(TargetKind::Page, &id, label))
        }
        Op::DeletePage { id } => {
            let position = page_position(project, &id)?;
            let page = project.pages.remove(position);
            for group in &mut project.page_groups {
                group.pages.retain(|page_id| page_id != &id);
            }
            for child in &mut project.pages {
                if child.parent == id {
                    child.parent = page.parent.clone();
                }
            }
            Ok(Applied::new(
                TargetKind::Page,
                &id,
                format!("Deleted page {}", page.title),
            ))
        }

        Op::AddSection {
            page,
            lang,
            kind,
            fields,
            index,
        } => {
            let kind = non_empty(&kind, "The section needs a kind.")?;
            let (title, sections) = sections_mut(project, &page, lang.as_deref(), now)?;
            let section = Section {
                id: new_id(),
                kind: kind.clone(),
                fields,
            };
            let id = section.id.clone();
            sections.insert(index.unwrap_or(sections.len()).min(sections.len()), section);
            Ok(
                Applied::new(TargetKind::Page, &page, format!("Added {kind} to {title}"))
                    .created(&id),
            )
        }
        Op::UpdateSection {
            page,
            lang,
            section,
            fields,
        } => {
            let (title, sections) = sections_mut(project, &page, lang.as_deref(), now)?;
            let position = section_position(sections, &section)?;
            let target = &mut sections[position];
            for (key, value) in fields {
                if value.is_null() {
                    target.fields.remove(&key);
                } else {
                    target.fields.insert(key, value);
                }
            }
            Ok(Applied::new(
                TargetKind::Page,
                &page,
                format!("Changed {} in {title}", target.kind),
            ))
        }
        Op::MoveSection {
            page,
            lang,
            section,
            index,
        } => {
            let (title, sections) = sections_mut(project, &page, lang.as_deref(), now)?;
            let position = section_position(sections, &section)?;
            let moved = sections.remove(position);
            let label = format!("Moved {} in {title}", moved.kind);
            sections.insert(index.min(sections.len()), moved);
            Ok(Applied::new(TargetKind::Page, &page, label))
        }
        Op::DuplicateSection {
            page,
            lang,
            section,
        } => {
            let (title, sections) = sections_mut(project, &page, lang.as_deref(), now)?;
            let position = section_position(sections, &section)?;
            let mut copy = sections[position].clone();
            copy.id = new_id();
            let id = copy.id.clone();
            let label = format!("Duplicated {} in {title}", copy.kind);
            sections.insert(position + 1, copy);
            Ok(Applied::new(TargetKind::Page, &page, label).created(&id))
        }
        Op::DeleteSection {
            page,
            lang,
            section,
        } => {
            let (title, sections) = sections_mut(project, &page, lang.as_deref(), now)?;
            let position = section_position(sections, &section)?;
            let removed = sections.remove(position);
            Ok(Applied::new(
                TargetKind::Page,
                &page,
                format!("Deleted {} from {title}", removed.kind),
            ))
        }

        Op::SetPageTranslation {
            page,
            lang,
            title,
            seo,
            copy_sections,
        } => {
            let lang = non_empty(&lang, "The translation needs a language.")?;
            if lang == project.settings.default_language() {
                return invalid(
                    "That is the site's default language; change the page itself instead.",
                );
            }
            let position = page_position(project, &page)?;
            let target = &mut project.pages[position];
            let own_sections = target.sections.clone();
            let translation = target.translations.entry(lang.clone()).or_default();
            if let Some(title) = title {
                translation.title = Some(title).filter(|t| !t.trim().is_empty());
            }
            if let Some(seo) = seo {
                translation.seo = Some(seo).filter(|s| !s.is_empty());
            }
            if copy_sections && translation.sections.as_ref().is_none_or(Vec::is_empty) {
                translation.sections = Some(own_sections);
            }
            target.updated_at = now;
            let label = format!("Changed the {lang} translation of {}", target.title);
            Ok(Applied::new(TargetKind::Page, &page, label))
        }
        Op::RemovePageTranslation { page, lang } => {
            let position = page_position(project, &page)?;
            let target = &mut project.pages[position];
            if target.translations.remove(&lang).is_none() {
                return invalid(format!("The page has no {lang} translation."));
            }
            target.updated_at = now;
            let label = format!("Removed the {lang} translation of {}", target.title);
            Ok(Applied::new(TargetKind::Page, &page, label))
        }

        Op::AddArticle { title } => {
            let title = non_empty(&title, "The article needs a title.")?;
            let mut article = BlogArticle::new(&title);
            article.slug = unique_article_slug(project, &article.slug, None);
            let id = article.id.clone();
            project.blog_articles.push(article);
            Ok(
                Applied::new(TargetKind::Article, &id, format!("Added article {title}"))
                    .created(&id),
            )
        }
        Op::UpdateArticle { id, patch } => {
            reject_keys(&patch, &["id", "createdAt", "updatedAt"])?;
            let position = article_position(project, &id)?;
            let before = &project.blog_articles[position];
            let was_published = before.is_published();
            let mut article: BlogArticle = patched(before, patch)?;
            article.title = non_empty(&article.title, "The article needs a title.")?;
            let slug = slugify(&article.slug);
            if slug.is_empty() {
                return invalid("The article needs a slug.");
            }
            article.slug = unique_article_slug(project, &slug, Some(&id));
            if article.status != "published" {
                article.status = "draft".to_string();
            }
            if article.is_published()
                && !was_published
                && !article.extra.contains_key("publishedAt")
            {
                article.extra.insert("publishedAt".into(), Value::from(now));
            }
            article.updated_at = now;
            let label = format!("Changed article {}", article.title);
            project.blog_articles[position] = article;
            Ok(Applied::new(TargetKind::Article, &id, label))
        }
        Op::DeleteArticle { id } => {
            let position = article_position(project, &id)?;
            let article = project.blog_articles.remove(position);
            Ok(Applied::new(
                TargetKind::Article,
                &id,
                format!("Deleted article {}", article.title),
            ))
        }

        Op::AddGroup { name } => {
            let name = non_empty(&name, "The group needs a name.")?;
            let group = PageGroup {
                id: new_id(),
                slug: slugify(&name),
                name: name.clone(),
                show_in_menu: true,
                show_in_dropdown: true,
                order: project.page_groups.len() as i64 + 1,
                ..PageGroup::default()
            };
            let id = group.id.clone();
            project.page_groups.push(group);
            Ok(Applied::new(TargetKind::Group, &id, format!("Added group {name}")).created(&id))
        }
        Op::UpdateGroup { id, patch } => {
            reject_keys(&patch, &["id"])?;
            let position = group_position(project, &id)?;
            let mut group: PageGroup = patched(&project.page_groups[position], patch)?;
            group.name = non_empty(&group.name, "The group needs a name.")?;
            group.slug = slugify(if group.slug.is_empty() {
                &group.name
            } else {
                &group.slug
            });
            group
                .pages
                .retain(|page| project.pages.iter().any(|p| &p.id == page));
            group.pages.dedup();
            let label = format!("Changed group {}", group.name);
            project.page_groups[position] = group;
            Ok(Applied::new(TargetKind::Group, &id, label))
        }
        Op::DeleteGroup { id } => {
            let position = group_position(project, &id)?;
            let group = project.page_groups.remove(position);
            for page in &mut project.pages {
                page.groups.retain(|group_id| group_id != &id);
            }
            Ok(Applied::new(
                TargetKind::Group,
                &id,
                format!("Deleted group {}", group.name),
            ))
        }

        Op::UpdateSettings { patch } => {
            let mut settings = patched(&project.settings, patch)?;
            settings.domain = settings.domain.trim().trim_end_matches('/').to_string();
            settings
                .languages
                .retain(|language| !language.code.trim().is_empty());
            project.settings = settings;
            Ok(Applied::new(
                TargetKind::Site,
                "",
                "Changed the site settings".into(),
            ))
        }
        Op::SetExtension { key, enabled } => {
            let key = non_empty(&key, "The extension needs a key.")?;
            project.extensions.insert(key.clone(), Value::Bool(enabled));
            let verb = if enabled { "on" } else { "off" };
            Ok(Applied::new(
                TargetKind::Site,
                "",
                format!("Switched {key} {verb}"),
            ))
        }
        Op::SetTable { key, rows } => {
            const RESERVED: &[&str] = &[
                "pages",
                "pageGroups",
                "blogArticles",
                "settings",
                "extensions",
                "acl",
                "uploads",
            ];
            let key = non_empty(&key, "The table needs a name.")?;
            if RESERVED.contains(&key.as_str()) {
                return invalid(format!("{key} is not a data table."));
            }
            let count = rows.len();
            project.tables.insert(key.clone(), Value::Array(rows));
            Ok(Applied::new(
                TargetKind::Site,
                "",
                format!("Saved {count} rows of {key}"),
            ))
        }
        Op::SetAcl { acl } => {
            project.acl = acl;
            Ok(Applied::new(
                TargetKind::Site,
                "",
                "Changed the access rules".into(),
            ))
        }
    }
}

fn non_empty(text: &str, message: &str) -> Result<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        invalid(message)
    } else {
        Ok(trimmed.to_string())
    }
}

fn reject_keys(patch: &Map<String, Value>, keys: &[&str]) -> Result<()> {
    match keys.iter().find(|key| patch.contains_key(**key)) {
        Some(key) => invalid(format!("{key} cannot be changed this way.")),
        None => Ok(()),
    }
}

/// A copy of `item` with the patch laid over it. A key set to `null` goes
/// back to its default.
fn patched<T: Serialize + DeserializeOwned>(item: &T, patch: Map<String, Value>) -> Result<T> {
    let Value::Object(mut map) = serde_json::to_value(item)? else {
        return invalid("Only objects can be patched.");
    };
    for (key, value) in patch {
        if value.is_null() {
            map.remove(&key);
        } else {
            map.insert(key, value);
        }
    }
    serde_json::from_value(Value::Object(map))
        .map_err(|error| Error::Invalid(format!("The change does not fit: {error}")))
}

fn page_position(project: &Project, id: &str) -> Result<usize> {
    match project.pages.iter().position(|p| p.id == id) {
        Some(position) => Ok(position),
        None => invalid(format!("There is no page with the id {id}.")),
    }
}

fn article_position(project: &Project, id: &str) -> Result<usize> {
    match project.blog_articles.iter().position(|a| a.id == id) {
        Some(position) => Ok(position),
        None => invalid(format!("There is no article with the id {id}.")),
    }
}

fn group_position(project: &Project, id: &str) -> Result<usize> {
    match project.page_groups.iter().position(|g| g.id == id) {
        Some(position) => Ok(position),
        None => invalid(format!("There is no group with the id {id}.")),
    }
}

fn section_position(sections: &[Section], id: &str) -> Result<usize> {
    match sections.iter().position(|s| s.id == id) {
        Some(position) => Ok(position),
        None => invalid(format!("There is no section with the id {id}.")),
    }
}

/// The sections of a page to edit, with the page title: the page's own, or
/// one language's. A language that has no sections of its own yet gets a copy
/// of the page's (same ids), so that editing it never changes the other
/// languages.
fn sections_mut<'a>(
    project: &'a mut Project,
    page: &str,
    lang: Option<&str>,
    now: u64,
) -> Result<(String, &'a mut Vec<Section>)> {
    let default_lang = project.settings.default_language().to_string();
    let position = page_position(project, page)?;
    let page = &mut project.pages[position];
    page.updated_at = now;
    let title = page.title.clone();
    match lang.filter(|lang| !lang.is_empty() && *lang != default_lang) {
        None => Ok((title, &mut page.sections)),
        Some(lang) => {
            let own = page.sections.clone();
            let translation: &mut PageTranslation =
                page.translations.entry(lang.to_string()).or_default();
            let sections = translation.sections.get_or_insert(own);
            Ok((format!("{title} ({lang})"), sections))
        }
    }
}

/// `wanted`, or `wanted-2`, `wanted-3` and so on until no other page has it.
fn unique_page_slug(project: &Project, wanted: &str, except: Option<&str>) -> String {
    unique_slug(wanted, |slug| {
        project
            .pages
            .iter()
            .any(|p| p.slug == slug && Some(p.id.as_str()) != except)
    })
}

fn unique_article_slug(project: &Project, wanted: &str, except: Option<&str>) -> String {
    unique_slug(wanted, |slug| {
        project
            .blog_articles
            .iter()
            .any(|a| a.slug == slug && Some(a.id.as_str()) != except)
    })
}

fn unique_slug(wanted: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = if wanted.is_empty() { "page" } else { wanted };
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|slug| !taken(slug))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn project() -> Project {
        Project::starter("Site")
    }

    fn add_page(project: &mut Project, title: &str) -> String {
        apply(
            project,
            Op::AddPage {
                title: title.into(),
                slug: None,
                index: None,
            },
        )
        .unwrap()
        .created
        .unwrap()
    }

    fn add_section(project: &mut Project, page: &str, kind: &str) -> String {
        apply(
            project,
            Op::AddSection {
                page: page.into(),
                lang: None,
                kind: kind.into(),
                fields: Map::new(),
                index: None,
            },
        )
        .unwrap()
        .created
        .unwrap()
    }

    #[test]
    fn ops_read_from_json() {
        let op: Op = serde_json::from_value(json!({
            "op": "updateSection", "page": "p", "section": "s", "fields": {"heading": "Hi"}
        }))
        .unwrap();
        assert_eq!(
            op,
            Op::UpdateSection {
                page: "p".into(),
                lang: None,
                section: "s".into(),
                fields: map(json!({"heading": "Hi"})),
            }
        );
        let op: Op = serde_json::from_value(
            json!({"op": "setPageTranslation", "page": "p", "lang": "sk", "copySections": true}),
        )
        .unwrap();
        assert!(matches!(
            op,
            Op::SetPageTranslation {
                copy_sections: true,
                ..
            }
        ));
    }

    #[test]
    fn pages_get_unique_slugs() {
        let mut project = project();
        let first = add_page(&mut project, "Ľuba Struková");
        let second = add_page(&mut project, "Ľuba Struková");
        assert_eq!(project.page(&first).unwrap().slug, "luba-strukova");
        assert_eq!(project.page(&second).unwrap().slug, "luba-strukova-2");
        apply(
            &mut project,
            Op::UpdatePage {
                id: second.clone(),
                patch: map(json!({"slug": "Home"})),
            },
        )
        .unwrap();
        assert_eq!(project.page(&second).unwrap().slug, "home-2");
        assert!(project.validate().is_empty());
    }

    #[test]
    fn update_page_patches_and_guards() {
        let mut project = project();
        let id = add_page(&mut project, "About");
        let applied = apply(
            &mut project,
            Op::UpdatePage {
                id: id.clone(),
                patch: map(json!({
                    "title": "About us",
                    "seo": {"description": "Who we are."},
                    "showInMenu": false,
                    "groups": ["missing"]
                })),
            },
        )
        .unwrap();
        assert_eq!(applied.label, "Changed page About us");
        let page = project.page(&id).unwrap();
        assert_eq!(page.seo.description, "Who we are.");
        assert!(!page.in_menu());
        assert!(page.groups.is_empty(), "unknown groups are dropped");

        apply(
            &mut project,
            Op::UpdatePage {
                id: id.clone(),
                patch: map(json!({"showInMenu": null})),
            },
        )
        .unwrap();
        assert!(project.page(&id).unwrap().in_menu());

        for patch in [
            json!({"id": "x"}),
            json!({"sections": []}),
            json!({"title": "  "}),
            json!({"slug": "!!!"}),
            json!({"title": 5}),
        ] {
            let before = project.clone();
            assert!(apply(
                &mut project,
                Op::UpdatePage {
                    id: id.clone(),
                    patch: map(patch)
                }
            )
            .is_err());
            assert_eq!(project, before, "a refused change leaves the project alone");
        }
    }

    #[test]
    fn move_duplicate_and_delete_pages() {
        let mut project = project();
        let about = add_page(&mut project, "About");
        add_section(&mut project, &about, "Boxes");
        let copy = apply(&mut project, Op::DuplicatePage { id: about.clone() })
            .unwrap()
            .created
            .unwrap();
        let copied = project.page(&copy).unwrap();
        assert_eq!(copied.slug, "about-copy");
        assert_eq!(copied.sections.len(), 1);
        assert_ne!(
            copied.sections[0].id,
            project.page(&about).unwrap().sections[0].id
        );

        apply(
            &mut project,
            Op::MovePage {
                id: copy.clone(),
                index: 0,
            },
        )
        .unwrap();
        assert_eq!(project.pages[0].id, copy);
        apply(
            &mut project,
            Op::MovePage {
                id: copy.clone(),
                index: 99,
            },
        )
        .unwrap();
        assert_eq!(project.pages.last().unwrap().id, copy);

        let group = apply(
            &mut project,
            Op::AddGroup {
                name: "More".into(),
            },
        )
        .unwrap()
        .created
        .unwrap();
        apply(
            &mut project,
            Op::UpdateGroup {
                id: group.clone(),
                patch: map(json!({"pages": [about, "ghost"]})),
            },
        )
        .unwrap();
        assert_eq!(project.page_groups[0].pages, vec![about.clone()]);
        apply(&mut project, Op::DeletePage { id: about.clone() }).unwrap();
        assert!(project.page(&about).is_none());
        assert!(
            project.page_groups[0].pages.is_empty(),
            "deleted pages leave their groups"
        );
        assert!(apply(&mut project, Op::DeletePage { id: about }).is_err());
    }

    #[test]
    fn pages_nest_without_loops() {
        let mut project = project();
        let first = project.pages[0].id.clone();
        let mut second = Page::new("Projects", "projects");
        let mut third = Page::new("One", "one");
        second.parent = first.clone();
        third.parent = second.id.clone();
        let (second_id, third_id) = (second.id.clone(), third.id.clone());
        project.pages.push(second);
        project.pages.push(third);

        let set = |project: &mut Project, id: &str, parent: &str| {
            apply(
                project,
                Op::UpdatePage {
                    id: id.to_string(),
                    patch: map(json!({"parent": parent})),
                },
            )
            .unwrap();
        };
        set(&mut project, &first, &third_id);
        assert_eq!(project.page(&first).unwrap().parent, "", "no loops");
        set(&mut project, &first, &first);
        assert_eq!(project.page(&first).unwrap().parent, "", "not under itself");
        set(&mut project, &third_id, "missing");
        assert_eq!(project.page(&third_id).unwrap().parent, "");
        set(&mut project, &third_id, &second_id);
        assert_eq!(project.page(&third_id).unwrap().parent, second_id);

        apply(&mut project, Op::DeletePage { id: second_id }).unwrap();
        assert_eq!(
            project.page(&third_id).unwrap().parent,
            first,
            "children move up when their parent goes"
        );
    }

    #[test]
    fn sections_add_update_move_duplicate_delete() {
        let mut project = project();
        let page = project.pages[0].id.clone();
        let a = add_section(&mut project, &page, "TitleSlide");
        let b = add_section(&mut project, &page, "Boxes");
        let c = apply(
            &mut project,
            Op::AddSection {
                page: page.clone(),
                lang: None,
                kind: "Video".into(),
                fields: map(json!({"youtubeUrl": "u"})),
                index: Some(0),
            },
        )
        .unwrap()
        .created
        .unwrap();
        let order = |project: &Project| -> Vec<String> {
            project.pages[0]
                .sections
                .iter()
                .map(|s| s.id.clone())
                .collect()
        };
        assert_eq!(order(&project), [c.clone(), a.clone(), b.clone()]);

        let applied = apply(
            &mut project,
            Op::UpdateSection {
                page: page.clone(),
                lang: None,
                section: a.clone(),
                fields: map(json!({"heading": "Hello", "text": "T"})),
            },
        )
        .unwrap();
        assert_eq!(applied.label, "Changed TitleSlide in Home");
        apply(
            &mut project,
            Op::UpdateSection {
                page: page.clone(),
                lang: None,
                section: a.clone(),
                fields: map(json!({"text": null})),
            },
        )
        .unwrap();
        let section = &project.pages[0].sections[1];
        assert_eq!(section.text("heading"), "Hello");
        assert!(!section.fields.contains_key("text"));

        apply(
            &mut project,
            Op::MoveSection {
                page: page.clone(),
                lang: None,
                section: c.clone(),
                index: 2,
            },
        )
        .unwrap();
        assert_eq!(order(&project), [a.clone(), b.clone(), c.clone()]);

        let copy = apply(
            &mut project,
            Op::DuplicateSection {
                page: page.clone(),
                lang: None,
                section: a.clone(),
            },
        )
        .unwrap()
        .created
        .unwrap();
        assert_eq!(
            order(&project),
            [a.clone(), copy.clone(), b.clone(), c.clone()]
        );
        assert_eq!(project.pages[0].sections[1].text("heading"), "Hello");

        apply(
            &mut project,
            Op::DeleteSection {
                page: page.clone(),
                lang: None,
                section: copy,
            },
        )
        .unwrap();
        assert_eq!(order(&project), [a, b, c]);
        assert!(apply(
            &mut project,
            Op::DeleteSection {
                page,
                lang: None,
                section: "ghost".into()
            }
        )
        .is_err());
    }

    #[test]
    fn a_language_gets_its_own_sections_on_first_edit() {
        let mut project = project();
        let page = project.pages[0].id.clone();
        let section = add_section(&mut project, &page, "RichText");
        apply(
            &mut project,
            Op::SetPageTranslation {
                page: page.clone(),
                lang: "sk".into(),
                title: Some("Domov".into()),
                seo: None,
                copy_sections: true,
            },
        )
        .unwrap();
        let translated = project.pages[0].translations["sk"]
            .sections
            .clone()
            .unwrap();
        assert_eq!(translated.len(), 1);
        assert_eq!(
            translated[0].id, section,
            "a copy keeps the ids, so a selection carries over"
        );

        apply(
            &mut project,
            Op::UpdateSection {
                page: page.clone(),
                lang: Some("sk".into()),
                section: translated[0].id.clone(),
                fields: map(json!({"text": "Ahoj"})),
            },
        )
        .unwrap();
        assert_eq!(project.pages[0].sections_in("sk")[0].text("text"), "Ahoj");
        assert_eq!(
            project.pages[0].sections[0].text("text"),
            "",
            "the default language is untouched"
        );
        assert_eq!(project.pages[0].title_in("sk"), "Domov");

        // Adding to a language that has no content of its own copies first.
        apply(
            &mut project,
            Op::AddSection {
                page: page.clone(),
                lang: Some("de".into()),
                kind: "Boxes".into(),
                fields: Map::new(),
                index: None,
            },
        )
        .unwrap();
        assert_eq!(project.pages[0].sections_in("de").len(), 2);
        assert_eq!(project.pages[0].sections.len(), 1);

        // The default language is the page itself.
        assert!(apply(
            &mut project,
            Op::SetPageTranslation {
                page: page.clone(),
                lang: "en".into(),
                title: None,
                seo: None,
                copy_sections: false
            },
        )
        .is_err());
        apply(
            &mut project,
            Op::AddSection {
                page: page.clone(),
                lang: Some("en".into()),
                kind: "Boxes".into(),
                fields: Map::new(),
                index: None,
            },
        )
        .unwrap();
        assert_eq!(project.pages[0].sections.len(), 2);

        apply(
            &mut project,
            Op::RemovePageTranslation {
                page: page.clone(),
                lang: "sk".into(),
            },
        )
        .unwrap();
        assert_eq!(project.pages[0].title_in("sk"), "Home");
        assert!(apply(
            &mut project,
            Op::RemovePageTranslation {
                page,
                lang: "sk".into()
            }
        )
        .is_err());
    }

    #[test]
    fn articles() {
        let mut project = project();
        let id = apply(
            &mut project,
            Op::AddArticle {
                title: "First post".into(),
            },
        )
        .unwrap()
        .created
        .unwrap();
        let other = apply(
            &mut project,
            Op::AddArticle {
                title: "First post".into(),
            },
        )
        .unwrap()
        .created
        .unwrap();
        assert_eq!(project.blog_articles[1].slug, "first-post-2");
        assert!(!project.blog_articles[0].is_published());

        apply(
            &mut project,
            Op::UpdateArticle {
                id: id.clone(),
                patch: map(json!({"status": "published", "content": "Hello", "tags": ["a"]})),
            },
        )
        .unwrap();
        let article = &project.blog_articles[0];
        assert!(article.is_published());
        assert!(article.extra["publishedAt"].as_u64().unwrap() > 0);
        assert_eq!(article.tags, ["a"]);

        apply(
            &mut project,
            Op::UpdateArticle {
                id: id.clone(),
                patch: map(json!({"status": "weird"})),
            },
        )
        .unwrap();
        assert_eq!(project.blog_articles[0].status, "draft");

        apply(&mut project, Op::DeleteArticle { id: other }).unwrap();
        assert_eq!(project.blog_articles.len(), 1);
        assert!(apply(
            &mut project,
            Op::UpdateArticle {
                id,
                patch: map(json!({"id": "z"}))
            }
        )
        .is_err());
    }

    #[test]
    fn groups() {
        let mut project = project();
        let page = project.pages[0].id.clone();
        let group = apply(
            &mut project,
            Op::AddGroup {
                name: "Main menu".into(),
            },
        )
        .unwrap()
        .created
        .unwrap();
        assert_eq!(project.page_groups[0].slug, "main-menu");
        apply(
            &mut project,
            Op::UpdatePage {
                id: page.clone(),
                patch: map(json!({"groups": [group]})),
            },
        )
        .unwrap();
        assert_eq!(project.pages[0].groups, vec![group.clone()]);
        apply(
            &mut project,
            Op::UpdateGroup {
                id: group.clone(),
                patch: map(json!({"showSitemap": true, "name": "Menu"})),
            },
        )
        .unwrap();
        assert!(project.page_groups[0].show_sitemap);
        apply(&mut project, Op::DeleteGroup { id: group }).unwrap();
        assert!(
            project.pages[0].groups.is_empty(),
            "pages forget a deleted group"
        );
    }

    #[test]
    fn settings_extensions_tables() {
        let mut project = project();
        apply(
            &mut project,
            Op::UpdateSettings {
                patch: map(json!({
                    "siteName": "New name", "domain": " example.com/ ",
                    "instagramUrl": "https://instagram.com/x",
                    "languages": [{"code": "en", "name": "English"}, {"code": " ", "name": "Blank"}]
                })),
            },
        )
        .unwrap();
        assert_eq!(project.settings.site_name, "New name");
        assert_eq!(project.settings.domain, "example.com");
        assert_eq!(project.settings.languages.len(), 1);
        assert_eq!(
            project.settings.extra["instagramUrl"],
            "https://instagram.com/x"
        );
        apply(
            &mut project,
            Op::UpdateSettings {
                patch: map(json!({"instagramUrl": null})),
            },
        )
        .unwrap();
        assert!(!project.settings.extra.contains_key("instagramUrl"));

        apply(
            &mut project,
            Op::SetExtension {
                key: "blog-extension-enabled".into(),
                enabled: false,
            },
        )
        .unwrap();
        assert!(!project.extension_enabled("blog-extension-enabled", true));

        apply(
            &mut project,
            Op::SetTable {
                key: "catRows".into(),
                rows: vec![json!({"name": "Tom"})],
            },
        )
        .unwrap();
        assert_eq!(project.table_rows("catRows").len(), 1);
        assert!(apply(
            &mut project,
            Op::SetTable {
                key: "pages".into(),
                rows: vec![]
            }
        )
        .is_err());

        apply(
            &mut project,
            Op::SetAcl {
                acl: json!({"roles": []}),
            },
        )
        .unwrap();
        assert!(project.acl.is_object());
    }
}
