//! An assistant that builds a site for its author.
//!
//! The assistant is a model run by Ollama on the author's own computer.
//! It is given the editor's operations as tools ([`tools`]) and works in
//! turns: the author writes, the model calls tools until it has done what
//! was asked, then answers in words. [`turn`] runs one such turn and reports
//! each step, so a window can show what is happening.
//!
//! The model sits behind [`Model`]; [`ollama::Ollama`] is the real one and
//! tests use their own. Nothing leaves the computer: Ollama is local.

pub mod ollama;
pub mod svg;
pub mod tools;

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};
use tables_server::Shared;

pub use tools::Ask;

/// What went wrong.
#[derive(Debug, thiserror::Error)]
pub enum AssistError {
    /// No Ollama answered at any address tried.
    #[error("Ollama was not found (tried {0}). Start Ollama, or write its address in the software settings.")]
    NotFound(String),
    #[error("Ollama has no models yet. Get one with: ollama pull qwen3")]
    NoModels,
    #[error("Ollama could not be reached: {0}")]
    Unreachable(String),
    /// Ollama answered with an error of its own, such as a model that
    /// cannot call tools.
    #[error("Ollama: {0}")]
    Model(String),
}

pub type Result<T> = std::result::Result<T, AssistError>;

/// A model that continues a conversation.
pub trait Model {
    /// The next message of the assistant, given the conversation so far and
    /// the tools it may call. The answer is the message as Ollama writes
    /// it: `content`, and `tool_calls` when it wants tools run.
    fn chat(&self, messages: &[Value], tools: &[Value]) -> Result<Value>;
}

/// A step of a turn, for the window to show.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The assistant said something.
    Said(String),
    /// A tool ran. `changed` says whether the project is different now.
    Did {
        line: String,
        failed: bool,
        changed: bool,
    },
    /// The assistant asks the window for something.
    Asked(Ask),
}

/// How many times the model may call tools in one turn before it has to
/// answer: enough to build a site of several pages, few enough to stop a
/// model that goes in circles.
pub const MAX_ROUNDS: usize = 40;

/// What the assistant is told about its job.
pub fn instructions() -> String {
    "You are the assistant inside TABLES CMS, an editor for static websites. \
     You build and change the open site for its author by calling tools. \
     A site has pages; a page is a column of sections; each section has a kind and fields. \
     Work like this: call read_site first to see what is there. \
     Before adding a kind of section you have not used yet, call section_kinds with that kind to learn its fields. \
     Then make the changes with the tools, one call per change, and check a page with read_page when unsure. \
     Write real, specific text for the site in the language its author writes in, never placeholder text. \
     Give every page an SEO title (about 60 characters) and description (50 to 160 characters) with update_page. \
     Images must be addresses of files that exist under files in read_site, or full https addresses the author gave; never invent an address. \
     You can make pictures yourself, as SVG drawings only: when the author asks for an icon, a logo, an illustration or any picture that is not among the files, write the SVG markup and store it with create_svg_image, then put the address it returns into the section's image field. \
     Never ask the author to upload a picture you could draw, and never say you cannot make images. Photographs are the one thing you cannot make; say so and offer a drawing. \
     Section content goes inside `fields`, under the exact keys section_kinds lists; text is plain text in quotes, never an object. \
     After add_section and update_section, look at the section in the answer: if it has a warning or empty fields, fill them before going on. \
     Never say a page is filled unless the tool answers showed its text. \
     If a tool answers with an error, read it, correct the call and try again. \
     Never publish on your own: publish_site only asks the author. \
     When you are done, say in a few plain sentences what you changed. Do not show JSON to the author."
        .to_string()
}

/// A conversation ready for its first message.
pub fn conversation() -> Vec<Value> {
    vec![json!({"role": "system", "content": instructions()})]
}

/// The arguments of a tool call as an object. Ollama gives an object; some
/// models give JSON in a string.
fn arguments(call: &Value) -> Value {
    match call.pointer("/function/arguments") {
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or_else(|_| json!({})),
        Some(Value::Object(map)) => Value::Object(map.clone()),
        _ => json!({}),
    }
}

/// Runs one turn: adds what the author wrote to `messages`, lets the model
/// call tools on the workspace until it answers in words, and leaves the
/// whole exchange in `messages` for the next turn.
///
/// `stop` ends the turn after the step in progress.
pub fn turn(
    model: &dyn Model,
    shared: &Shared,
    messages: &mut Vec<Value>,
    said: &str,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Event),
) -> Result<()> {
    messages.push(json!({"role": "user", "content": said}));
    let tools = tools::definitions();
    for _ in 0..MAX_ROUNDS {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let message = model.chat(messages, &tools)?;
        let words = message
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let calls: Vec<Value> = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        messages.push(message);
        if !words.is_empty() {
            report(Event::Said(words));
        }
        if calls.is_empty() {
            return Ok(());
        }
        for call in calls {
            let name = call
                .pointer("/function/name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let outcome = tools::run(shared, &name, &arguments(&call));
            report(Event::Did {
                line: outcome.line.clone(),
                failed: outcome.failed,
                changed: outcome.changed,
            });
            if let Some(ask) = outcome.ask {
                report(Event::Asked(ask));
            }
            messages.push(json!({
                "role": "tool",
                "tool_name": name,
                "content": outcome.answer.to_string(),
            }));
        }
    }
    report(Event::Said(
        "I stopped here: that was a long run of steps. Tell me to go on if there is more to do."
            .to_string(),
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use tables_core::{Project, ProjectFile};
    use tables_server::Workspace;

    /// A model that plays back a script: each entry is the list of tool
    /// calls of one answer, or words.
    struct Script {
        steps: RefCell<Vec<Value>>,
        seen: RefCell<Vec<Vec<Value>>>,
    }

    impl Script {
        fn new(steps: Vec<Value>) -> Self {
            Script {
                steps: RefCell::new(steps),
                seen: RefCell::new(Vec::new()),
            }
        }
    }

    fn call(name: &str, args: Value) -> Value {
        json!({"function": {"name": name, "arguments": args}})
    }

    impl Model for Script {
        fn chat(&self, messages: &[Value], tools: &[Value]) -> Result<Value> {
            assert!(tools.len() > 15);
            self.seen.borrow_mut().push(messages.to_vec());
            let mut steps = self.steps.borrow_mut();
            if steps.is_empty() {
                return Ok(json!({"role": "assistant", "content": "Done."}));
            }
            Ok(match steps.remove(0) {
                Value::String(words) => json!({"role": "assistant", "content": words}),
                calls => json!({"role": "assistant", "content": "", "tool_calls": calls}),
            })
        }
    }

    #[test]
    fn the_assistant_draws_a_picture_and_puts_it_on_a_page() {
        let (_dir, shared) = site();
        let smiley = r##"<svg viewBox="0 0 100 100"><circle cx="50" cy="50" r="45" fill="#fc0"/>
            <circle cx="35" cy="40" r="5"/><circle cx="65" cy="40" r="5"/>
            <path d="M30 60 Q50 80 70 60" fill="none" stroke="#000" stroke-width="4"/></svg>"##;

        // What could run a script never becomes a file.
        let refused = tools::run(
            &shared,
            "create_svg_image",
            &json!({"name": "bad", "svg": "<svg viewBox='0 0 1 1'><script>x()</script><rect/></svg>"}),
        );
        assert!(refused.failed, "{refused:?}");
        assert!(shared.lock().uploads().unwrap().is_empty());
        let nothing = tools::run(&shared, "create_svg_image", &json!({"name": "none"}));
        assert!(nothing.failed);

        let drawn = tools::run(
            &shared,
            "create_svg_image",
            &json!({"name": "Smiley Face.svg", "svg": smiley}),
        );
        assert!(!drawn.failed, "{drawn:?}");
        assert!(drawn.changed);
        assert_eq!(drawn.answer["address"], "/uploads/smiley-face.svg");
        assert_eq!(drawn.line, "Drew the picture smiley-face.svg");
        let stored = {
            let workspace = shared.lock();
            let path = workspace.upload_path("smiley-face.svg").unwrap();
            std::fs::read_to_string(path).unwrap()
        };
        assert!(stored.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));

        // A second drawing of the same name gets a name of its own.
        let again = tools::run(
            &shared,
            "create_svg_image",
            &json!({"filename": "smiley-face", "content": smiley}),
        );
        assert_eq!(again.answer["address"], "/uploads/smiley-face-2.svg");

        // The address is taken by an image field and reaches the built site.
        let placed = tools::run(
            &shared,
            "add_section",
            &json!({"page": "home", "kind": "Split", "fields": {
                "heading": "Hello", "image": "/uploads/smiley-face.svg", "imageAlt": "A smiling face"
            }}),
        );
        assert!(!placed.failed, "{placed:?}");
        // A title slide shows its picture as the background; "image" finds it.
        let slide = tools::run(
            &shared,
            "add_section",
            &json!({"page": "home", "kind": "TitleSlide", "fields": {
                "heading": "Welcome", "image": "/uploads/smiley-face-2.svg"
            }}),
        );
        assert!(!slide.failed, "{slide:?}");
        assert_eq!(
            slide.answer["section"]["fields"]["backgroundImage"],
            "/uploads/smiley-face-2.svg"
        );
        let workspace = shared.lock();
        let site = workspace.preview();
        let home = String::from_utf8_lossy(&site.files["index.html"]).to_string();
        assert!(home.contains("/uploads/smiley-face.svg"), "{home}");

        // The model is told it can draw, and what to do without a file.
        assert!(instructions().contains("create_svg_image"));
        let names: Vec<String> = tools::definitions()
            .iter()
            .map(|tool| tool["function"]["name"].as_str().unwrap().to_string())
            .collect();
        assert!(names.contains(&"create_svg_image".to_string()));
    }

    fn site() -> (tempfile::TempDir, Shared) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("demo.tables");
        ProjectFile::new("demo", Project::starter("Demo"))
            .save(&path)
            .unwrap();
        let shared = Shared::new(Workspace::open(&path, None).unwrap());
        (dir, shared)
    }

    fn run(shared: &Shared, steps: Vec<Value>) -> (Vec<Event>, Vec<Value>, Script) {
        let script = Script::new(steps);
        let mut messages = conversation();
        let mut events = Vec::new();
        turn(
            &script,
            shared,
            &mut messages,
            "Build me a site",
            &AtomicBool::new(false),
            &mut |event| events.push(event),
        )
        .unwrap();
        (events, messages, script)
    }

    #[test]
    fn a_site_is_built_through_the_tools() {
        let (_dir, shared) = site();
        let (events, messages, script) = run(
            &shared,
            vec![
                json!([
                    call("read_site", json!({})),
                    call("section_kinds", json!({"kind": "cards"}))
                ]),
                json!([
                    call(
                        "update_settings",
                        json!({"settings": {"siteName": "Bakery", "domain": "bakery.example", "search": true}})
                    ),
                    call("add_page", json!({"title": "Bread", "show_in_menu": true})),
                    call("add_page", json!({"title": "Rye", "parent": "bread"})),
                ]),
                json!([
                    // Arguments as JSON in a string, a page by title, a kind by label.
                    json!({"function": {"name": "add_section", "arguments": "{\"page\":\"Bread\",\"kind\":\"Cards\",\"fields\":{\"heading\":\"Our loaves\"}}"}}),
                    call(
                        "add_section",
                        json!({"page": "bread", "kind": "RichText", "position": 1})
                    ),
                    call(
                        "update_page",
                        json!({"page": "bread", "seo_title": "Bread baked every morning", "seo_description": "Sourdough, rye and white loaves baked fresh every morning in our bakery."})
                    ),
                ]),
                json!([
                    call(
                        "update_section",
                        json!({"page": "bread", "section": 2, "fields": {"heading": "Loaves of the week"}})
                    ),
                    call(
                        "move_section",
                        json!({"page": "bread", "section": "2", "position": 1})
                    ),
                    call(
                        "add_article",
                        json!({"title": "Why rye", "content": "# Rye\n\nIt keeps.", "status": "published"})
                    ),
                    call(
                        "apply_operation",
                        json!({"operation": {"op": "addGroup", "name": "Shop"}})
                    ),
                    call("open_preview", json!({})),
                    call("publish_site", json!({})),
                ]),
                json!("The site has a Bread page now."),
            ],
        );

        let workspace = shared.lock();
        let project = workspace.project();
        assert_eq!(project.settings.site_name, "Bakery");
        assert!(project.settings.search);
        let bread = project
            .pages
            .iter()
            .find(|page| page.slug == "bread")
            .unwrap();
        let rye = project
            .pages
            .iter()
            .find(|page| page.slug == "rye")
            .unwrap();
        assert_eq!(rye.parent, bread.id);
        assert_eq!(bread.seo.title, "Bread baked every morning");
        let kinds: Vec<&str> = bread.sections.iter().map(|s| s.kind.as_str()).collect();
        assert_eq!(kinds, ["Cards", "RichText"]);
        assert_eq!(bread.sections[0].fields["heading"], "Loaves of the week");
        // Given content of its own, the section holds no sample text.
        assert!(
            !bread.sections[0].fields.contains_key("items") || bread.sections[0].fields.len() == 1
        );
        // Added bare, a section starts with its sample content.
        assert!(!bread.sections[1].fields.is_empty());
        assert_eq!(project.blog_articles[0].status, "published");
        assert_eq!(project.page_groups[0].name, "Shop");
        // Each change is a step of undo.
        assert!(workspace.can_undo());
        drop(workspace);

        assert!(events.contains(&Event::Asked(Ask::Preview)));
        assert!(events.contains(&Event::Asked(Ask::Publish)));
        assert_eq!(
            events.last().unwrap(),
            &Event::Said("The site has a Bread page now.".into())
        );
        let failed: Vec<&Event> = events
            .iter()
            .filter(|event| matches!(event, Event::Did { failed: true, .. }))
            .collect();
        assert!(failed.is_empty(), "{failed:?}");

        // The model read each result before its next step.
        let second = &script.seen.borrow()[1];
        let result = second.last().unwrap();
        assert_eq!(result["role"], "tool");
        assert_eq!(result["tool_name"], "section_kinds");
        assert!(result["content"].as_str().unwrap().contains("startsWith"));
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[1]["content"], "Build me a site");
    }

    #[test]
    fn a_wrong_call_is_explained_to_the_model_and_changes_nothing() {
        let (_dir, shared) = site();
        let (events, messages, _) = run(
            &shared,
            vec![json!([
                call("delete_page", json!({"page": "nowhere"})),
                call(
                    "add_section",
                    json!({"page": "home", "kind": "Carousel3000"})
                ),
                call(
                    "update_section",
                    json!({"page": "home", "section": 99, "fields": {"a": 1}})
                ),
                call(
                    "apply_operation",
                    json!({"operation": {"op": "formatDisk"}})
                ),
                call("fly", json!({})),
            ])],
        );
        let problems: Vec<String> = events
            .iter()
            .filter_map(|event| match event {
                Event::Did {
                    line,
                    failed: true,
                    changed: false,
                } => Some(line.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(problems.len(), 5, "{events:?}");
        assert!(problems[0].contains("The pages are: home"));
        assert!(problems[1].contains("section_kinds"));
        assert!(!shared.lock().can_undo());
        let told = messages.iter().filter(|m| m["role"] == "tool").count();
        assert_eq!(told, 5);
    }

    fn told(messages: &[Value], nth: usize) -> Value {
        let results: Vec<&Value> = messages.iter().filter(|m| m["role"] == "tool").collect();
        serde_json::from_str(results[nth]["content"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn section_content_lands_in_real_fields_or_the_model_is_told() {
        let (_dir, shared) = site();
        let (events, messages, _) = run(
            &shared,
            vec![json!([
                // 0: other names for the fields, text wrapped in an object,
                // paragraphs as a list: all of it is understood.
                call(
                    "add_section",
                    json!({"page": "home", "kind": "Split", "fields": {
                        "title": {"text": "Bread since 1921"},
                        "body": ["Baked at four.", "Sold by nine."],
                        "eyebrow": "Welcome",
                        "imageSide": "Left",
                    }})
                ),
                // 1: fields beside `fields` instead of in it.
                call(
                    "update_section",
                    json!({"page": "home", "section": 1, "heading": "Bread since 1921!"})
                ),
                // 2: a field that does not exist is refused, with the real ones.
                call(
                    "update_section",
                    json!({"page": "home", "section": 1, "fields": {"paragraphs": "x"}})
                ),
                // 3: a picture that was never uploaded is refused.
                call(
                    "update_section",
                    json!({"page": "home", "section": 1, "fields": {"image": "/uploads/bakery.jpg"}})
                ),
                // 4: an object where text belongs is refused.
                call(
                    "update_section",
                    json!({"page": "home", "section": 1, "fields": {"text": {"blocks": [1, 2]}}})
                ),
                // 5: a wrong choice is refused.
                call(
                    "update_section",
                    json!({"page": "home", "section": 1, "fields": {"imageSide": "top"}})
                ),
                // 6: a section left without words is flagged.
                call(
                    "add_section",
                    json!({"page": "home", "kind": "Split", "fields": {"eyebrow": "", "tone": "dark"}})
                ),
                // 7: list items by other names, and a bare text as an item.
                call(
                    "add_section",
                    json!({"page": "home", "kind": "Cards", "fields": {
                        "heading": "Loaves",
                        "items": [{"name": "Rye", "description": "Dark and dense."}, "Sourdough"],
                    }})
                ),
                // 8: sections cannot slip past the checks.
                call(
                    "apply_operation",
                    json!({"operation": {"op": "updateSection", "page": "x", "section": "y", "fields": {"zzz": 1}}})
                ),
            ])],
        );
        let workspace = shared.lock();
        let home = workspace
            .project()
            .pages
            .iter()
            .find(|page| page.slug == "home")
            .unwrap();
        let first = &home.sections[0].fields;
        assert_eq!(first["heading"], "Bread since 1921!");
        assert_eq!(first["text"], "<p>Baked at four.</p><p>Sold by nine.</p>");
        assert_eq!(first["imageSide"], "left");
        assert!(!first.contains_key("title") && !first.contains_key("image"));
        let cards = &home.sections[2].fields;
        let items = cards["cards"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["heading"], "Rye");
        let words = cards["cards"].to_string();
        assert!(
            words.contains("Rye")
                && words.contains("Dark and dense.")
                && words.contains("Sourdough"),
            "{words}"
        );
        drop(workspace);

        // The model was shown the section after each change.
        assert_eq!(
            told(&messages, 0)["section"]["fields"]["heading"],
            "Bread since 1921"
        );
        assert_eq!(
            told(&messages, 1)["section"]["fields"]["heading"],
            "Bread since 1921!"
        );
        let refused = told(&messages, 2)["error"].as_str().unwrap().to_string();
        assert!(
            refused.contains("no field \"paragraphs\"") && refused.contains("heading (text"),
            "{refused}"
        );
        assert!(told(&messages, 3)["error"]
            .as_str()
            .unwrap()
            .contains("No files are uploaded"));
        assert!(told(&messages, 4)["error"]
            .as_str()
            .unwrap()
            .contains("plain text"));
        assert!(told(&messages, 5)["error"]
            .as_str()
            .unwrap()
            .contains("right, left"));
        assert!(told(&messages, 6)["warning"]
            .as_str()
            .unwrap()
            .contains("shows no text"));
        assert!(told(&messages, 8)["error"]
            .as_str()
            .unwrap()
            .contains("update_section"));
        // And so was the author.
        assert!(events.iter().any(|event| matches!(event, Event::Did { line, .. } if line.ends_with("(it shows no text yet)"))), "{events:?}");
        let failed = events
            .iter()
            .filter(|event| matches!(event, Event::Did { failed: true, .. }))
            .count();
        assert_eq!(failed, 5, "{events:?}");
    }

    #[test]
    fn a_turn_ends_when_stopped_or_when_the_model_goes_in_circles() {
        let (_dir, shared) = site();
        let script = Script::new(vec![json!([call("read_site", json!({}))]); MAX_ROUNDS + 5]);
        let mut messages = conversation();
        let mut events = Vec::new();
        turn(
            &script,
            &shared,
            &mut messages,
            "Go",
            &AtomicBool::new(false),
            &mut |event| {
                events.push(event);
            },
        )
        .unwrap();
        assert_eq!(script.seen.borrow().len(), MAX_ROUNDS);
        assert!(matches!(events.last(), Some(Event::Said(words)) if words.contains("stopped")));

        let script = Script::new(vec![json!([call("read_site", json!({}))])]);
        let mut events = Vec::new();
        turn(
            &script,
            &shared,
            &mut conversation(),
            "Go",
            &AtomicBool::new(true),
            &mut |event| {
                events.push(event);
            },
        )
        .unwrap();
        assert!(events.is_empty() && script.seen.borrow().is_empty());
    }

    #[test]
    fn undo_export_and_reading_work() {
        let (dir, shared) = site();
        let (events, messages, _) = run(
            &shared,
            vec![json!([
                call("add_page", json!({"title": "Gone soon"})),
                call("undo", json!({})),
                call("redo", json!({})),
                call("undo", json!({})),
                call("read_page", json!({"page": "home"})),
                call("section_kinds", json!({})),
                call("export_site", json!({})),
            ])],
        );
        assert!(
            events
                .iter()
                .all(|event| !matches!(event, Event::Did { failed: true, .. })),
            "{events:?}"
        );
        assert_eq!(
            shared.lock().project().pages.len(),
            Project::starter("Demo").pages.len()
        );
        assert!(
            dir.path().join("demo").exists() || shared.lock().out_dir().join("index.html").exists()
        );
        let kinds = messages
            .iter()
            .rev()
            .find(|m| m["tool_name"] == "section_kinds")
            .unwrap();
        let listed: Value = serde_json::from_str(kinds["content"].as_str().unwrap()).unwrap();
        assert_eq!(
            listed["kinds"].as_array().unwrap().len(),
            tables_site::schema::schemas().len()
        );
    }
}
