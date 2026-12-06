//! What the assistant can do to a site: the same operations the editor
//! applies, offered to the model as tools.
//!
//! Every change goes through [`tables_core::Op`], so the assistant edits a
//! site by the editor's own rules and each change is one step of undo.

use serde_json::{json, Map, Value};
use tables_core::{Op, Page, Project};
use tables_server::{Shared, Workspace};
use tables_site::schema::{Field, FieldType, KindSchema};
use tables_site::{routes, schema, seo};

/// Something the assistant asks of the window rather than of the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Open the preview in the browser.
    Preview,
    /// Publish to Vercel. The window asks the person first.
    Publish,
}

/// What a tool call came to.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// What the model reads back.
    pub answer: Value,
    /// Whether the project was changed.
    pub changed: bool,
    pub ask: Option<Ask>,
    /// One line for the person: "Added section Cards to Home".
    pub line: String,
    pub failed: bool,
}

impl Outcome {
    fn read(line: impl Into<String>, answer: Value) -> Self {
        Outcome {
            answer,
            changed: false,
            ask: None,
            line: line.into(),
            failed: false,
        }
    }

    fn fail(message: impl Into<String>) -> Self {
        let message = message.into();
        Outcome {
            answer: json!({"error": message}),
            changed: false,
            ask: None,
            line: message,
            failed: true,
        }
    }
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": {
                "type": "object",
                "properties": properties,
                "required": required,
            }
        }
    })
}

/// The tools, as Ollama's chat endpoint takes them.
pub fn definitions() -> Vec<Value> {
    let page = json!({"type": "string", "description": "A page: its id, its slug or its title."});
    let section = json!({"type": "string", "description": "A section: its id, or its number on the page counted from 1."});
    let lang = json!({"type": "string", "description": "A language code, only to change that language's own copy of the page. Leave out normally."});
    vec![
        tool(
            "read_site",
            "The whole site in outline: settings, languages, pages with their sections (id, kind, heading), blog articles, data tables, uploaded files and what the SEO check still finds. Call this first.",
            json!({}),
            &[],
        ),
        tool(
            "read_page",
            "One page in full: every section with all of its fields.",
            json!({"page": page}),
            &["page"],
        ),
        tool(
            "section_kinds",
            "Without `kind`: every kind of section there is, with what it is for. With `kind`: that kind's fields (key, type, choices, the fields of list items) and the content a new section starts with.",
            json!({"kind": {"type": "string", "description": "A kind, such as Split or Cards."}}),
            &[],
        ),
        tool(
            "add_page",
            "Adds an empty page. Returns its id.",
            json!({
                "title": {"type": "string"},
                "slug": {"type": "string", "description": "The address of the page; made from the title when left out."},
                "parent": {"type": "string", "description": "A page this one sits under (id, slug or title)."},
                "show_in_menu": {"type": "boolean"},
            }),
            &["title"],
        ),
        tool(
            "update_page",
            "Changes a page: its title, address, the page it sits under, whether the menu shows it, and its SEO title and description.",
            json!({
                "page": page,
                "title": {"type": "string"},
                "slug": {"type": "string"},
                "parent": {"type": "string", "description": "A page to sit under, or an empty text for none."},
                "show_in_menu": {"type": "boolean"},
                "seo_title": {"type": "string", "description": "The title in search results, about 60 characters."},
                "seo_description": {"type": "string", "description": "The description in search results, 50 to 160 characters."},
                "seo_image": {"type": "string", "description": "The image shown when the page is shared."},
                "noindex": {"type": "boolean", "description": "Keep the page out of search engines."},
            }),
            &["page"],
        ),
        tool(
            "move_page",
            "Moves a page to a place in the list of pages, counted from 1.",
            json!({"page": page, "position": {"type": "integer"}}),
            &["page", "position"],
        ),
        tool("delete_page", "Deletes a page.", json!({"page": page}), &["page"]),
        tool(
            "add_section",
            "Adds a section of a kind to a page, at the end or at `position`. Give its content in `fields`, by the keys that section_kinds lists for the kind; call section_kinds with the kind first. Text fields take plain text in quotes. The answer shows the section as it is now.",
            json!({
                "page": page,
                "kind": {"type": "string"},
                "fields": {"type": "object", "description": "Field values by key, such as {\"heading\": \"Our bread\", \"text\": \"Baked every morning.\"}."},
                "position": {"type": "integer", "description": "Where on the page, counted from 1."},
                "lang": lang,
            }),
            &["page", "kind"],
        ),
        tool(
            "update_section",
            "Sets fields of a section, in `fields`, by the keys of its kind (see section_kinds or read_page). Only the fields given change; a field set to null is removed; a list field is replaced as a whole. Text fields take plain text in quotes. The answer shows the section as it is now.",
            json!({"page": page, "section": section, "fields": {"type": "object", "description": "Field values by key, such as {\"heading\": \"Our bread\", \"text\": \"Baked every morning.\"}."}, "lang": lang}),
            &["page", "section", "fields"],
        ),
        tool(
            "move_section",
            "Moves a section to a place on its page, counted from 1.",
            json!({"page": page, "section": section, "position": {"type": "integer"}, "lang": lang}),
            &["page", "section", "position"],
        ),
        tool(
            "delete_section",
            "Deletes a section.",
            json!({"page": page, "section": section, "lang": lang}),
            &["page", "section"],
        ),
        tool(
            "update_settings",
            "Changes site settings. Keys: siteName, siteDescription, siteLogo, domain (without https://), author, language, languages (a list of {code, name}), headerDarkTheme, search (a search box in the header), theme (an object: colours, fonts and corner radius), footer ({text, email, showPages, columns: [{heading, links: [{label, link}]}], note}), vercelProject. A key set to null is reset.",
            json!({"settings": {"type": "object"}}),
            &["settings"],
        ),
        tool(
            "add_article",
            "Adds a blog article and fills it. `content` is Markdown. `status` is draft or published.",
            json!({
                "title": {"type": "string"},
                "content": {"type": "string"},
                "excerpt": {"type": "string"},
                "category": {"type": "string"},
                "tags": {"type": "array", "items": {"type": "string"}},
                "image": {"type": "string"},
                "status": {"type": "string", "enum": ["draft", "published"]},
            }),
            &["title"],
        ),
        tool(
            "update_article",
            "Changes fields of a blog article: title, slug, content (Markdown), excerpt, author, image, status, category, tags, seo.",
            json!({"article": {"type": "string", "description": "The article: its id, slug or title."}, "changes": {"type": "object"}}),
            &["article", "changes"],
        ),
        tool(
            "apply_operation",
            "Applies any editing operation of the editor, for what the other tools do not cover. `operation` is an object with `op` and its fields: duplicatePage {id}, duplicateSection {page, section, lang?}, setPageTranslation {page, lang, title?, seo?, copySections?}, removePageTranslation {page, lang}, deleteArticle {id}, addGroup {name}, updateGroup {id, patch}, deleteGroup {id}, setExtension {key, enabled}, setTable {key, rows}. Ids must be real ids here.",
            json!({"operation": {"type": "object"}}),
            &["operation"],
        ),
        tool(
            "create_svg_image",
            "Makes a picture for the site from SVG markup you write: an icon, a logo, an illustration, a pattern. Stores it with the site's files and answers with its address, which you then put into an image field with add_section or update_section. Only SVG can be made: shapes, paths, text and gradients, with a viewBox; no scripts, no links to other files, no embedded pictures. If the answer is an error, correct the markup and call again.",
            json!({
                "name": {"type": "string", "description": "A short file name for the picture, for example bread or smiley-face."},
                "svg": {"type": "string", "description": "The whole SVG markup, from <svg viewBox=\"...\"> to </svg>."}
            }),
            &["name", "svg"],
        ),
        tool("undo", "Takes back the last change.", json!({}), &[]),
        tool("redo", "Brings back the change just undone.", json!({}), &[]),
        tool(
            "open_preview",
            "Opens the site in the person's browser as it will be, before publishing.",
            json!({}),
            &[],
        ),
        tool(
            "export_site",
            "Writes the finished site to its folder on this computer. Nothing is sent anywhere.",
            json!({}),
            &[],
        ),
        tool(
            "publish_site",
            "Asks the person to publish the site to Vercel. They confirm it in the window; it is not published until they do.",
            json!({}),
            &[],
        ),
    ]
}

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim)
}

fn object(args: &Value, key: &str) -> Map<String, Value> {
    match args.get(key) {
        Some(Value::Object(map)) => map.clone(),
        // Some models write an object argument as JSON in a string.
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or_default(),
        _ => Map::new(),
    }
}

/// A place counted from 1, as an index counted from 0.
fn position(args: &Value) -> Option<usize> {
    let value = args.get("position")?;
    let number = value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))?;
    Some(usize::try_from(number).ok()?.saturating_sub(1))
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn find_page<'a>(project: &'a Project, name: &str) -> Result<&'a Page, String> {
    let name = name.trim().trim_matches('/');
    let pages = &project.pages;
    pages
        .iter()
        .find(|page| page.id == name)
        .or_else(|| pages.iter().find(|page| same(&page.slug, name)))
        .or_else(|| pages.iter().find(|page| same(&page.title, name)))
        .or_else(|| {
            // "home" and an empty name mean the home page.
            (name.is_empty() || same(name, "home"))
                .then(|| routes::home_page(project))
                .flatten()
        })
        .ok_or_else(|| {
            let known: Vec<&str> = pages.iter().map(|page| page.slug.as_str()).collect();
            format!(
                "There is no page \"{name}\". The pages are: {}.",
                known.join(", ")
            )
        })
}

fn page_arg<'a>(project: &'a Project, args: &Value) -> Result<&'a Page, String> {
    let name = text(args, "page").ok_or("Say which page.")?;
    find_page(project, name)
}

fn language(project: &Project, args: &Value) -> Option<String> {
    let lang = text(args, "lang").filter(|lang| !lang.is_empty())?;
    (lang != project.settings.default_language()).then(|| lang.to_string())
}

fn section_arg(project: &Project, page: &Page, args: &Value) -> Result<String, String> {
    let lang = language(project, args);
    let sections = page.sections_in(
        lang.as_deref()
            .unwrap_or(project.settings.default_language()),
    );
    let value = args.get("section").ok_or("Say which section.")?;
    let name = match value {
        Value::String(name) => name.trim().to_string(),
        other => other.to_string(),
    };
    if let Some(found) = sections.iter().find(|section| section.id == name) {
        return Ok(found.id.clone());
    }
    if let Ok(number) = name.parse::<usize>() {
        if let Some(found) = number.checked_sub(1).and_then(|index| sections.get(index)) {
            return Ok(found.id.clone());
        }
    }
    Err(format!(
        "The page {} has no section \"{name}\"; it has {} sections. Use read_page to see them.",
        page.title,
        sections.len()
    ))
}

/// The schema of a kind, by its name or its label.
fn kind_named(name: &str) -> Option<KindSchema> {
    schema::schemas()
        .into_iter()
        .find(|kind| same(kind.kind, name) || same(kind.label, name))
}

fn type_name(field: &Field) -> &'static str {
    match field.field_type {
        FieldType::Text | FieldType::Url | FieldType::Color => "text",
        FieldType::RichText => "text, may hold <p>, <strong>, <em>, <a>",
        FieldType::Code => "HTML",
        FieldType::Media => "address of an uploaded file, or an https address",
        FieldType::Number => "number",
        FieldType::Bool => "true or false",
        FieldType::Select => "one of its choices",
        FieldType::List => "list of items",
    }
}

fn field_list(fields: &[Field]) -> String {
    fields
        .iter()
        .map(|field| format!("{} ({})", field.key, type_name(field)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Names models reach for that mean one of the real fields.
fn alias<'a>(fields: &'a [Field], key: &str) -> Option<&'a Field> {
    // "items" and the like mean the list of the section, whatever its key.
    if matches!(
        key.to_lowercase().as_str(),
        "items" | "list" | "entries" | "elements" | "rows" | "children"
    ) {
        return fields
            .iter()
            .find(|field| field.field_type == FieldType::List && field.key != "buttons");
    }
    let wanted: &[&str] = match key.to_lowercase().as_str() {
        "title" | "headline" | "header" | "name" => &["heading", "title", "name"],
        "body" | "content" | "description" | "paragraph" | "copy" | "html" | "subheading" => {
            &["text", "content", "description"]
        }
        "subtitle" | "kicker" | "tagline" | "label" => &["eyebrow", "subtitle", "text"],
        "image" | "picture" | "photo" | "img" | "src" | "imageurl" | "image_url" | "svg"
        | "illustration" | "background" => &["image", "src", "backgroundImage", "icon", "logo"],
        "alttext" | "alt_text" | "imagealt" => &["alt"],
        "link" | "href" | "url" => &["link", "url", "href"],
        "cta" | "actions" | "links" => &["buttons", "links"],
        _ => &[],
    };
    wanted
        .iter()
        .find_map(|name| fields.iter().find(|field| field.key == *name))
}

/// A value as text, for a field that holds text: models also send numbers,
/// lists of paragraphs, and objects wrapped around the text.
fn as_text(field: &Field, value: Value) -> Result<String, String> {
    match value {
        Value::String(text) => Ok(text),
        Value::Number(number) => Ok(number.to_string()),
        Value::Bool(flag) => Ok(flag.to_string()),
        Value::Array(parts) => {
            let parts: Vec<String> = parts
                .into_iter()
                .map(|part| as_text(field, part))
                .collect::<Result<_, _>>()?;
            Ok(if field.field_type == FieldType::RichText {
                parts.iter().map(|part| format!("<p>{part}</p>")).collect()
            } else {
                parts.join(" ")
            })
        }
        Value::Object(map) => ["text", "value", "content", "html", "url", "src"]
            .iter()
            .find_map(|key| map.get(*key).and_then(Value::as_str))
            .map(str::to_string)
            .ok_or_else(|| {
                format!(
                    "The field {} takes plain text in quotes, not an object.",
                    field.key
                )
            }),
        Value::Null => Ok(String::new()),
    }
}

/// Makes a value fit its field, or says why it cannot.
fn fit(field: &Field, value: Value, files: &[String]) -> Result<Value, String> {
    if value.is_null() {
        return Ok(Value::Null);
    }
    Ok(match field.field_type {
        FieldType::Text
        | FieldType::RichText
        | FieldType::Code
        | FieldType::Url
        | FieldType::Color => json!(as_text(field, value)?),
        FieldType::Media => {
            let address = as_text(field, value)?.trim().to_string();
            let known = address.is_empty()
                || address.starts_with("https://")
                || address.starts_with("http://")
                || files.contains(&address);
            if !known {
                let have = if files.is_empty() {
                    "No files are uploaded".to_string()
                } else {
                    format!("The uploaded files are: {}", files.join(", "))
                };
                return Err(format!(
                    "There is no file \"{address}\" for the field {}. {have}. Draw the picture with create_svg_image and use the address it answers with, or leave the field out.",
                    field.key
                ));
            }
            json!(address)
        }
        FieldType::Number => match &value {
            Value::Number(_) => value,
            Value::String(text) => text
                .trim()
                .parse::<f64>()
                .map(|number| json!(number))
                .map_err(|_| format!("The field {} takes a number.", field.key))?,
            _ => return Err(format!("The field {} takes a number.", field.key)),
        },
        FieldType::Bool => match &value {
            Value::Bool(_) => value,
            Value::String(text) if same(text, "true") || same(text, "yes") => json!(true),
            Value::String(text) if same(text, "false") || same(text, "no") => json!(false),
            _ => return Err(format!("The field {} takes true or false.", field.key)),
        },
        FieldType::Select => {
            let chosen = as_text(field, value)?;
            let found = field
                .options
                .iter()
                .find(|(option, label)| same(option, &chosen) || same(label, &chosen));
            match found {
                Some((option, _)) => json!(option),
                None => {
                    let choices: Vec<&str> =
                        field.options.iter().map(|(option, _)| *option).collect();
                    return Err(format!(
                        "The field {} takes one of: {}.",
                        field.key,
                        choices.join(", ")
                    ));
                }
            }
        }
        FieldType::List => {
            let items = match value {
                Value::Array(items) => items,
                // A list written as JSON in a string.
                Value::String(text) => serde_json::from_str::<Vec<Value>>(&text).map_err(|_| {
                    format!(
                        "The field {} takes a list of items, each an object.",
                        field.key
                    )
                })?,
                Value::Object(map) => vec![Value::Object(map)],
                _ => {
                    return Err(format!(
                        "The field {} takes a list of items, each an object.",
                        field.key
                    ))
                }
            };
            let mut list = Vec::new();
            for item in items {
                let map = match item {
                    Value::Object(map) => map,
                    // A bare text stands for the item's first field.
                    Value::String(text) => match field.item.iter().find(|inner| {
                        matches!(inner.field_type, FieldType::Text | FieldType::RichText)
                    }) {
                        Some(first) => Map::from_iter([(first.key.to_string(), json!(text))]),
                        None => continue,
                    },
                    _ => {
                        return Err(format!(
                            "Each item of {} is an object with: {}.",
                            field.key,
                            field_list(&field.item)
                        ))
                    }
                };
                let what = format!("An item of {}", field.key);
                list.push(Value::Object(fit_all(&field.item, &what, map, files)?));
            }
            json!(list)
        }
    })
}

/// Checks a set of fields against a schema: every key must be a field (or
/// a common other name for one), and every value must fit.
fn fit_all(
    fields: &[Field],
    what: &str,
    given: Map<String, Value>,
    files: &[String],
) -> Result<Map<String, Value>, String> {
    let mut fitted = Map::new();
    for (key, value) in given {
        let field = fields
            .iter()
            .find(|field| field.key == key)
            .or_else(|| fields.iter().find(|field| same(field.key, &key)))
            .or_else(|| alias(fields, &key).filter(|field| !fitted.contains_key(field.key)));
        let Some(field) = field else {
            // Ids and the like that items carry are kept as they are.
            if key == "id" {
                fitted.insert(key, value);
                continue;
            }
            return Err(format!(
                "{what} has no field \"{key}\". Its fields are: {}.",
                field_list(fields)
            ));
        };
        fitted.insert(field.key.to_string(), fit(field, value, files)?);
    }
    Ok(fitted)
}

/// The fields a tool call gives for a section: those under `fields`, and
/// those a model put beside it by mistake.
fn given_fields(kind: Option<&KindSchema>, args: &Value) -> Map<String, Value> {
    let mut fields = object(args, "fields");
    const OWN: &[&str] = &["page", "section", "kind", "fields", "position", "lang"];
    if let (Some(kind), Some(args)) = (kind, args.as_object()) {
        for (key, value) in args {
            let is_field = kind.fields.iter().any(|field| same(field.key, key))
                || alias(&kind.fields, key).is_some();
            if !OWN.contains(&key.as_str()) && is_field && !fields.contains_key(key) {
                fields.insert(key.clone(), value.clone());
            }
        }
    }
    fields
}

/// Text without its tags, to see whether anything is shown.
fn bare(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in text.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

/// Whether a value shows any words.
fn shows_text(value: &Value) -> bool {
    match value {
        Value::String(text) => !bare(text).is_empty(),
        Value::Array(items) => items.iter().any(shows_text),
        Value::Object(map) => map
            .iter()
            .any(|(key, value)| key != "id" && shows_text(value)),
        _ => false,
    }
}

/// The text fields of a section that are still empty.
fn empty_fields(kind: &KindSchema, fields: &Map<String, Value>) -> Vec<&'static str> {
    kind.fields
        .iter()
        .filter(|field| {
            matches!(
                field.field_type,
                FieldType::Text | FieldType::RichText | FieldType::List
            ) && !matches!(field.key, "eyebrow" | "note" | "alt" | "tone")
                && !fields.get(field.key).is_some_and(shows_text)
        })
        .map(|field| field.key)
        .collect()
}

/// The first words of a section, to tell it from the others.
fn gist(fields: &Map<String, Value>) -> String {
    for key in ["heading", "title", "text", "quote", "content"] {
        if let Some(Value::String(words)) = fields.get(key) {
            if !words.trim().is_empty() {
                return words.chars().take(70).collect();
            }
        }
    }
    String::new()
}

fn page_outline(project: &Project, page: &Page) -> Value {
    let lang = project.settings.default_language();
    let sections: Vec<Value> = page
        .sections
        .iter()
        .enumerate()
        .map(|(index, section)| {
            json!({"number": index + 1, "id": section.id, "kind": section.kind, "says": gist(&section.fields)})
        })
        .collect();
    let parent = project.page(&page.parent).map(|parent| parent.slug.clone());
    json!({
        "id": page.id,
        "title": page.title,
        "slug": page.slug,
        "address": routes::page_path(project, page, lang),
        "parent": parent,
        "inMenu": page.in_menu(),
        "seo": page.seo,
        "sections": sections,
    })
}

fn read_site(workspace: &Workspace) -> Value {
    let project = workspace.project();
    let settings = serde_json::to_value(&project.settings).unwrap_or(Value::Null);
    let pages: Vec<Value> = project
        .pages
        .iter()
        .map(|page| page_outline(project, page))
        .collect();
    let articles: Vec<Value> = project
        .blog_articles
        .iter()
        .map(|article| {
            json!({"id": article.id, "title": article.title, "slug": article.slug, "status": article.status})
        })
        .collect();
    let tables: Vec<Value> = project
        .tables
        .iter()
        .map(|(key, rows)| json!({"key": key, "rows": rows.as_array().map_or(0, Vec::len)}))
        .collect();
    let files: Vec<String> = workspace
        .uploads()
        .unwrap_or_default()
        .into_iter()
        .map(|upload| upload.url)
        .collect();
    let checks: Vec<String> = seo::audit(project)
        .into_iter()
        .map(|finding| {
            if finding.path.is_empty() {
                finding.message
            } else {
                format!("{}: {}", finding.path, finding.message)
            }
        })
        .collect();
    json!({
        "settings": settings,
        "home": routes::home_page(project).map(|page| page.slug.clone()),
        "pages": pages,
        "articles": articles,
        "tables": tables,
        "files": files,
        "seoChecks": checks,
        "unpublishedChanges": workspace.has_unpublished_changes(),
    })
}

fn section_kinds(args: &Value) -> Outcome {
    match text(args, "kind").filter(|kind| !kind.is_empty()) {
        None => {
            let kinds: Vec<Value> = schema::schemas()
                .into_iter()
                .map(|kind| json!({"kind": kind.kind, "name": kind.label, "for": kind.description}))
                .collect();
            Outcome::read("Looked at the kinds of section", json!({"kinds": kinds}))
        }
        Some(name) => {
            let found = schema::schemas()
                .into_iter()
                .find(|kind| same(kind.kind, name) || same(kind.label, name));
            match found {
                Some(kind) => Outcome::read(
                    format!("Looked at the fields of {}", kind.label),
                    json!({
                        "kind": kind.kind,
                        "name": kind.label,
                        "for": kind.description,
                        "fields": kind.fields,
                        "everySectionAlsoTakes": {"tone": "page, soft, light, dark or accent: the colours of the section"},
                        "startsWith": kind.starter,
                    }),
                ),
                None => Outcome::fail(format!(
                    "There is no kind \"{name}\". Call section_kinds without a kind to see them all."
                )),
            }
        }
    }
}

/// Applies an operation and says what it did.
fn apply(shared: &Shared, op: Op) -> Outcome {
    match shared.change(|workspace| workspace.apply(op)) {
        Ok(applied) => {
            let mut answer = json!({"done": applied.label});
            if let Some(created) = &applied.created {
                answer["id"] = json!(created);
            }
            Outcome {
                answer,
                changed: true,
                ask: None,
                line: applied.label,
                failed: false,
            }
        }
        Err(error) => Outcome::fail(error.to_string()),
    }
}

/// Adds to the answer what the section holds now, so the model sees the
/// result instead of assuming it, and says so when the section shows no
/// words: a section "filled" with nothing is the mistake to catch.
fn report_section(
    shared: &Shared,
    outcome: &mut Outcome,
    page: &str,
    lang: Option<&str>,
    section: Option<&str>,
) {
    let workspace = shared.lock();
    let project = workspace.project();
    let Some(page) = project.page(page) else {
        return;
    };
    let language = lang.unwrap_or(project.settings.default_language());
    let Some(section) = page
        .sections_in(language)
        .iter()
        .find(|candidate| Some(candidate.id.as_str()) == section)
    else {
        return;
    };
    outcome.answer["section"] =
        json!({"id": section.id, "kind": section.kind, "fields": section.fields});
    if let Some(kind) = kind_named(&section.kind) {
        let empty = empty_fields(&kind, &section.fields);
        // Words, not settings: a tone or a side shows nothing by itself.
        let shows = kind.fields.iter().any(|field| {
            matches!(
                field.field_type,
                FieldType::Text | FieldType::RichText | FieldType::List
            ) && section.fields.get(field.key).is_some_and(shows_text)
        });
        if !shows {
            outcome.answer["warning"] = json!(format!(
                "This section shows no text at all. Fill it with update_section; its text fields are: {}.",
                empty.join(", ")
            ));
            outcome.line = format!("{} (it shows no text yet)", outcome.line);
        } else if !empty.is_empty() {
            outcome.answer["stillEmpty"] = json!(empty);
        }
    }
}

/// Works out the operation a tool call stands for.
fn operation(
    project: &Project,
    files: &[String],
    name: &str,
    args: &Value,
) -> Result<Vec<Op>, String> {
    let lang = language(project, args);
    Ok(match name {
        "update_page" => {
            let page = page_arg(project, args)?;
            let mut patch = Map::new();
            for key in ["title", "slug"] {
                if let Some(value) = text(args, key) {
                    patch.insert(key.into(), json!(value));
                }
            }
            if let Some(parent) = text(args, "parent") {
                let id = if parent.is_empty() {
                    String::new()
                } else {
                    find_page(project, parent)?.id.clone()
                };
                patch.insert("parent".into(), json!(id));
            }
            if let Some(show) = args.get("show_in_menu").and_then(Value::as_bool) {
                patch.insert("showInMenu".into(), json!(show));
            }
            let mut seo = page.seo.clone();
            let mut seo_changed = false;
            if let Some(value) = text(args, "seo_title") {
                seo.title = value.to_string();
                seo_changed = true;
            }
            if let Some(value) = text(args, "seo_description") {
                seo.description = value.to_string();
                seo_changed = true;
            }
            if let Some(value) = text(args, "seo_image") {
                seo.image = value.to_string();
                seo_changed = true;
            }
            if let Some(value) = args.get("noindex").and_then(Value::as_bool) {
                seo.noindex = value;
                seo_changed = true;
            }
            if seo_changed {
                patch.insert("seo".into(), json!(seo));
            }
            if patch.is_empty() {
                return Err("Nothing to change was given.".into());
            }
            vec![Op::UpdatePage {
                id: page.id.clone(),
                patch,
            }]
        }
        "move_page" => vec![Op::MovePage {
            id: page_arg(project, args)?.id.clone(),
            index: position(args).ok_or("Say the position, counted from 1.")?,
        }],
        "delete_page" => vec![Op::DeletePage {
            id: page_arg(project, args)?.id.clone(),
        }],
        "add_section" => {
            let page = page_arg(project, args)?;
            let wanted = text(args, "kind").ok_or("Say the kind of section.")?;
            let kind = kind_named(wanted).ok_or_else(|| {
                format!("There is no kind \"{wanted}\". Call section_kinds to see them all.")
            })?;
            // The sample content is for a section added bare. Given fields
            // of its own, the section holds those and nothing made up.
            let given = given_fields(Some(&kind), args);
            let fields = if given.is_empty() {
                kind.starter.clone()
            } else {
                let mut fields = fit_all(&kind.fields, kind.kind, given, files)?;
                fields.retain(|_, value| !value.is_null());
                fields
            };
            vec![Op::AddSection {
                page: page.id.clone(),
                lang,
                kind: kind.kind.to_string(),
                fields,
                index: position(args),
            }]
        }
        "update_section" => {
            let page = page_arg(project, args)?;
            let id = section_arg(project, page, args)?;
            let language = lang
                .as_deref()
                .unwrap_or(project.settings.default_language());
            let kind = page
                .sections_in(language)
                .iter()
                .find(|section| section.id == id)
                .and_then(|section| kind_named(&section.kind));
            let mut fields = given_fields(kind.as_ref(), args);
            if fields.is_empty() {
                return Err("Give the fields to change inside `fields`, as an object such as {\"heading\": \"Our bread\"}.".into());
            }
            if let Some(kind) = &kind {
                fields = fit_all(&kind.fields, kind.kind, fields, files)?;
            }
            vec![Op::UpdateSection {
                page: page.id.clone(),
                section: id,
                lang,
                fields,
            }]
        }
        "move_section" => {
            let page = page_arg(project, args)?;
            vec![Op::MoveSection {
                page: page.id.clone(),
                section: section_arg(project, page, args)?,
                lang,
                index: position(args).ok_or("Say the position, counted from 1.")?,
            }]
        }
        "delete_section" => {
            let page = page_arg(project, args)?;
            vec![Op::DeleteSection {
                page: page.id.clone(),
                section: section_arg(project, page, args)?,
                lang,
            }]
        }
        "update_settings" => {
            let patch = object(args, "settings");
            if patch.is_empty() {
                return Err("Give the settings to change, as an object.".into());
            }
            vec![Op::UpdateSettings { patch }]
        }
        "update_article" => {
            let name = text(args, "article").ok_or("Say which article.")?;
            let articles = &project.blog_articles;
            let article = articles
                .iter()
                .find(|article| article.id == name)
                .or_else(|| articles.iter().find(|article| same(&article.slug, name)))
                .or_else(|| articles.iter().find(|article| same(&article.title, name)))
                .ok_or_else(|| format!("There is no article \"{name}\"."))?;
            let patch = object(args, "changes");
            if patch.is_empty() {
                return Err("Give the changes, as an object.".into());
            }
            vec![Op::UpdateArticle {
                id: article.id.clone(),
                patch,
            }]
        }
        "apply_operation" => {
            let op: Op = serde_json::from_value(Value::Object(object(args, "operation")))
                .map_err(|error| format!("That is not an operation the editor knows: {error}"))?;
            if matches!(op, Op::AddSection { .. } | Op::UpdateSection { .. }) {
                return Err("Use add_section and update_section for sections.".into());
            }
            vec![op]
        }
        other => return Err(format!("There is no tool \"{other}\".")),
    })
}

/// Runs one tool call.
pub fn run(shared: &Shared, name: &str, args: &Value) -> Outcome {
    match name {
        "read_site" => {
            let answer = read_site(&shared.lock());
            Outcome::read("Read the site", answer)
        }
        "read_page" => {
            let workspace = shared.lock();
            let project = workspace.project();
            match page_arg(project, args) {
                Ok(page) => {
                    let mut answer = page_outline(project, page);
                    answer["sections"] = json!(page.sections);
                    let translated: Vec<&String> = page.translations.keys().collect();
                    answer["translatedInto"] = json!(translated);
                    Outcome::read(format!("Read the page {}", page.title), answer)
                }
                Err(problem) => Outcome::fail(problem),
            }
        }
        "section_kinds" => section_kinds(args),
        "add_page" => {
            let Some(title) = text(args, "title").filter(|title| !title.is_empty()) else {
                return Outcome::fail("The page needs a title.");
            };
            let slug = text(args, "slug")
                .filter(|slug| !slug.is_empty())
                .map(str::to_string);
            let mut outcome = apply(
                shared,
                Op::AddPage {
                    title: title.to_string(),
                    slug,
                    index: None,
                },
            );
            // The parent and the menu are set on the page once it exists.
            let id = outcome
                .answer
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string);
            if let (false, Some(id)) = (outcome.failed, id) {
                let mut more = json!({"page": id});
                for key in ["parent", "show_in_menu"] {
                    if let Some(value) = args.get(key) {
                        more[key] = value.clone();
                    }
                }
                if more.as_object().is_some_and(|map| map.len() > 1) {
                    let next = run(shared, "update_page", &more);
                    if next.failed {
                        outcome.answer["note"] = next.answer["error"].clone();
                    }
                }
            }
            outcome
        }
        "add_article" => {
            let Some(title) = text(args, "title").filter(|title| !title.is_empty()) else {
                return Outcome::fail("The article needs a title.");
            };
            let mut outcome = apply(
                shared,
                Op::AddArticle {
                    title: title.to_string(),
                },
            );
            let id = outcome
                .answer
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string);
            if let (false, Some(id)) = (outcome.failed, id) {
                let mut patch = Map::new();
                for key in ["content", "excerpt", "category", "tags", "image", "status"] {
                    if let Some(value) = args.get(key) {
                        patch.insert(key.into(), value.clone());
                    }
                }
                if !patch.is_empty() {
                    let next = apply(shared, Op::UpdateArticle { id, patch });
                    if next.failed {
                        outcome.answer["note"] = next.answer["error"].clone();
                    }
                }
            }
            outcome
        }
        "undo" | "redo" => {
            let result = shared.change(|workspace| {
                if name == "undo" {
                    workspace.undo()
                } else {
                    workspace.redo()
                }
            });
            match result {
                Ok(()) => Outcome {
                    answer: json!({"done": name}),
                    changed: true,
                    ask: None,
                    line: if name == "undo" {
                        "Undid the last change"
                    } else {
                        "Redid the change"
                    }
                    .to_string(),
                    failed: false,
                },
                Err(error) => Outcome::fail(error.to_string()),
            }
        }
        "create_svg_image" => {
            // Models put the markup under several names.
            let markup = ["svg", "content", "markup", "code", "source"]
                .iter()
                .find_map(|key| text(args, key).filter(|markup| !markup.trim().is_empty()));
            let Some(markup) = markup else {
                return Outcome::fail(
                    "create_svg_image needs `svg`: the whole SVG markup, from <svg to </svg>.",
                );
            };
            let drawing = match crate::svg::clean(markup) {
                Ok(drawing) => drawing,
                Err(problem) => return Outcome::fail(problem),
            };
            let name = text(args, "name")
                .or_else(|| text(args, "filename"))
                .or_else(|| text(args, "file"))
                .unwrap_or("drawing")
                .trim();
            let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
            let stem = name
                .strip_suffix(".svg")
                .or_else(|| name.strip_suffix(".SVG"))
                .unwrap_or(name)
                .replace('.', "-");
            let stem = if stem.trim().is_empty() {
                "drawing".to_string()
            } else {
                stem
            };
            let file = format!("{stem}.svg");
            match shared.change(|workspace| workspace.add_upload(&file, drawing.as_bytes())) {
                Ok(upload) => Outcome {
                    answer: json!({
                        "address": upload.url,
                        "next": "Put this address into the image field of the section that should show the picture.",
                    }),
                    changed: true,
                    ask: None,
                    line: format!("Drew the picture {}", upload.name),
                    failed: false,
                },
                Err(error) => Outcome::fail(error.to_string()),
            }
        }
        "export_site" => match shared.change(Workspace::publish) {
            Ok(report) => Outcome {
                answer: json!({"files": report.files + report.uploads, "folder": report.folder}),
                changed: true,
                ask: None,
                line: format!("Exported the site to {}", report.folder),
                failed: false,
            },
            Err(error) => Outcome::fail(error.to_string()),
        },
        "open_preview" => Outcome {
            ask: Some(Ask::Preview),
            ..Outcome::read(
                "Opened the preview",
                json!({"done": "The preview opens in the browser."}),
            )
        },
        "publish_site" => Outcome {
            ask: Some(Ask::Publish),
            ..Outcome::read(
                "Asked to publish",
                json!({"asked": "The person was asked to confirm publishing in the window. It is not published yet; tell them to press Publish there."}),
            )
        },
        _ => {
            let ops = {
                let workspace = shared.lock();
                let files: Vec<String> = workspace
                    .uploads()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|upload| upload.url)
                    .collect();
                operation(workspace.project(), &files, name, args)
            };
            match ops {
                Ok(ops) => {
                    let mut last = Outcome::fail("Nothing was done.");
                    for op in ops {
                        let about = match &op {
                            Op::AddSection { page, lang, .. } => {
                                Some((page.clone(), lang.clone(), None))
                            }
                            Op::UpdateSection {
                                page,
                                lang,
                                section,
                                ..
                            } => Some((page.clone(), lang.clone(), Some(section.clone()))),
                            _ => None,
                        };
                        last = apply(shared, op);
                        if last.failed {
                            break;
                        }
                        if let Some((page, lang, section)) = about {
                            let section = section.or_else(|| {
                                last.answer
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                            });
                            report_section(
                                shared,
                                &mut last,
                                &page,
                                lang.as_deref(),
                                section.as_deref(),
                            );
                        }
                    }
                    last
                }
                Err(problem) => Outcome::fail(problem),
            }
        }
    }
}
