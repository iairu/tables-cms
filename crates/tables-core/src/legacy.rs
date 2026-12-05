//! Reading project data written by the earlier versions.
//!
//! The Electron/Gatsby and the Tauri/Svelte versions wrote the same data
//! under slightly different names: a page's title was `title` or `name`, its
//! content was `rows` or `components`, and each block named its type
//! `component`. [`migrate`] rewrites such data in place to the names in
//! [`crate::model`], so the rest of the code reads one shape only.

use serde_json::{Map, Value};

use crate::model::new_id;

/// Brings project data up to the current shape. Data already in the current
/// shape is left as it is.
pub fn migrate(data: &mut Value) {
    let Some(project) = data.as_object_mut() else {
        return;
    };
    drop_nulls(project);

    if let Some(pages) = project.get_mut("pages").and_then(Value::as_array_mut) {
        for page in pages.iter_mut().filter_map(Value::as_object_mut) {
            migrate_page(page);
        }
    }
    for key in ["pageGroups", "blogArticles", "uploads"] {
        if let Some(items) = project.get_mut(key).and_then(Value::as_array_mut) {
            for item in items.iter_mut().filter_map(Value::as_object_mut) {
                drop_nulls(item);
            }
        }
    }
    if let Some(settings) = project.get_mut("settings").and_then(Value::as_object_mut) {
        drop_nulls(settings);
        prefer(settings, "siteName", &["siteTitle"]);
        prefer(settings, "language", &["defaultLang"]);
    }
}

fn migrate_page(page: &mut Map<String, Value>) {
    drop_nulls(page);
    migrate_page_content(page);
    prefer(page, "updatedAt", &["lastEdited"]);
    if let Some(translations) = page.get_mut("translations").and_then(Value::as_object_mut) {
        for translation in translations.values_mut().filter_map(Value::as_object_mut) {
            drop_nulls(translation);
            migrate_page_content(translation);
        }
    }
}

/// The part pages and their translations share: the title and the sections.
fn migrate_page_content(page: &mut Map<String, Value>) {
    prefer(page, "title", &["name"]);
    prefer(page, "sections", &["components", "rows"]);
    if let Some(sections) = page.get_mut("sections").and_then(Value::as_array_mut) {
        for section in sections.iter_mut().filter_map(Value::as_object_mut) {
            drop_nulls(section);
            prefer(section, "kind", &["component"]);
            let has_id = match section.get("id") {
                Some(Value::String(id)) => !id.is_empty(),
                Some(Value::Number(_)) => true,
                _ => false,
            };
            if !has_id {
                section.insert("id".into(), Value::String(new_id()));
            }
        }
    }
}

/// Keeps `key` when it holds something, otherwise fills it from the first of
/// `older` that does. The older keys are removed either way.
fn prefer(map: &mut Map<String, Value>, key: &str, older: &[&str]) {
    let mut found = map.get(key).filter(|v| !is_blank(v)).cloned();
    for name in older {
        if let Some(value) = map.remove(*name) {
            if found.is_none() && !is_blank(&value) {
                found = Some(value);
            }
        }
    }
    if let Some(value) = found {
        map.insert(key.to_string(), value);
    }
}

fn is_blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        _ => false,
    }
}

/// Removes keys set to `null`, so they read as "not set" instead of failing
/// to parse as a list or a text.
fn drop_nulls(map: &mut Map<String, Value>) {
    map.retain(|_, value| !value.is_null());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;
    use serde_json::json;

    #[test]
    fn gatsby_era_pages() {
        let mut data = json!({
            "pages": [{
                "id": 1711111111111u64,
                "title": "Home",
                "slug": "home",
                "lastEdited": 1711111111999u64,
                "rows": [{"component": "TitleSlide", "fields": {"heading": "Hello"}}]
            }],
            "extensions": null,
            "settings": {"siteTitle": "Old site", "defaultLang": "sk"}
        });
        migrate(&mut data);
        let project: Project = serde_json::from_value(data).unwrap();
        let page = &project.pages[0];
        assert_eq!(page.id, "1711111111111");
        assert_eq!(page.title, "Home");
        assert_eq!(page.updated_at, 1711111111999);
        assert_eq!(page.sections[0].kind, "TitleSlide");
        assert_eq!(page.sections[0].text("heading"), "Hello");
        assert!(!page.sections[0].id.is_empty());
        assert_eq!(project.settings.site_name, "Old site");
        assert_eq!(project.settings.language, "sk");
        assert!(!page.extra.contains_key("rows"));
    }

    #[test]
    fn svelte_era_pages_with_both_names() {
        let mut data = json!({
            "pages": [{
                "id": "7", "title": "Kept", "name": "Dropped", "slug": "p",
                "components": [{"component": "Boxes", "fields": {}}],
                "translations": {"sk": {"name": "Strana", "rows": []}}
            }]
        });
        migrate(&mut data);
        let project: Project = serde_json::from_value(data).unwrap();
        let page = &project.pages[0];
        assert_eq!(page.title, "Kept");
        assert_eq!(page.sections.len(), 1);
        assert_eq!(page.translations["sk"].title.as_deref(), Some("Strana"));
        assert!(page.extra.is_empty());
    }

    #[test]
    fn current_data_is_untouched() {
        let mut data = json!({
            "pages": [{
                "id": "a", "title": "T", "slug": "t",
                "sections": [{"id": "s1", "kind": "Video", "fields": {"youtubeUrl": "u"}}]
            }],
            "settings": {"siteName": "S", "language": "en"}
        });
        let before = data.clone();
        migrate(&mut data);
        assert_eq!(data, before);
    }

    #[test]
    fn nulls_read_as_not_set() {
        let mut data = json!({
            "pages": null,
            "blogArticles": [{"id": "1", "title": "A", "tags": null, "publishedAt": null}],
            "settings": {"languages": null}
        });
        migrate(&mut data);
        let project: Project = serde_json::from_value(data).unwrap();
        assert!(project.pages.is_empty());
        assert!(project.blog_articles[0].tags.is_empty());
    }
}
