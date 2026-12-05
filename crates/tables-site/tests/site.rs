//! The generator, end to end: a project in, a site out.

use serde_json::json;
use tables_core::{BlogArticle, Language, Page, PageGroup, PageTranslation, Project, Section};
use tables_site::seo::{self, Severity};
use tables_site::{build, BuildOptions, Mode, Site};

fn section(kind: &str, fields: serde_json::Value) -> Section {
    let mut section = Section::new(kind);
    section.fields = fields.as_object().unwrap().clone();
    section
}

fn sample() -> Project {
    let mut project = Project::starter("Struk Show");
    project.settings.domain = "example.com".into();
    project.settings.site_description = "Concerts, music and stories from the Struk family.".into();
    project.settings.author = "Brian Struk".into();
    project
        .settings
        .extra
        .insert("instagramUrl".into(), json!("https://instagram.com/x"));

    let home = &mut project.pages[0];
    home.sections = vec![
        section(
            "TitleSlide",
            json!({"heading": "Welcome <em>home</em>", "text": "<p>Live music since 1999.</p>",
                   "backgroundImage": "/uploads/hero.jpg", "darkTheme": true,
                   "buttons": [{"title": "Shows", "link": "/shows/", "showAsButton": true},
                               {"title": "Tickets", "link": "https://t.example", "openAsPopup": true}]}),
        ),
        section(
            "Boxes",
            json!({"boxes": [{"heading": "One", "text": "First box", "horizontalAdjustment": 10},
                             {"heading": "Two", "icon": "/uploads/two.svg"}]}),
        ),
        section(
            "Reviews",
            json!({"reviews": [{"text": "Great", "author": "A", "stars": 4},
                                              {"text": "Superb", "author": "B", "stars": 5}]}),
        ),
    ];

    let mut shows = Page::new("Shows", "shows");
    shows.seo.description =
        "Every upcoming show of the Struk Show, with dates, places and tickets.".into();
    shows.sections = vec![
        section(
            "Slide",
            json!({"leftHeading": "On tour", "leftText": "Dates below",
                                "rightBackgroundImage": "/uploads/a(1).jpg", "largerSlide": true}),
        ),
        section(
            "Video",
            json!({"youtubeUrl": "https://www.youtube.com/watch?v=abc_123-X&t=4", "videoTitle": "Trailer"}),
        ),
        section(
            "References",
            json!({"images": [{"imageUrl": "/uploads/r1.png", "altText": "Radio One"},
                                                {"imageUrl": "/uploads/r2.png"}]}),
        ),
        section(
            "Ranking",
            json!({"ranks": [{"heading": "120", "subheading": "shows"}]}),
        ),
        section(
            "Infobar",
            json!({"text": "New album out", "buttons": [{"title": "Listen", "link": "/listen"}]}),
        ),
        section(
            "Flies",
            json!({"flies": [{"backgroundImage": "/uploads/fly.png", "rotation": 12, "marginFromTop": "20"}]}),
        ),
        section(
            "Slideshow",
            json!({"slides": [{"backgroundImage": "/uploads/s1.jpg", "heading": "S1"},
                                               {"backgroundImage": "/uploads/s2.jpg", "heading": "S2"}]}),
        ),
        section(
            "RichText",
            json!({"heading": "About", "text": "<p>Body</p>"}),
        ),
        section(
            "Image",
            json!({"src": "/uploads/i.jpg", "alt": "A stage", "caption": "Live"}),
        ),
        section("Html", json!({"html": "<div id=\"custom\">raw</div>"})),
        section("Mystery", json!({})),
    ];
    shows.translations.insert(
        "sk".into(),
        PageTranslation {
            title: Some("Koncerty".into()),
            ..Default::default()
        },
    );
    let shows_id = shows.id.clone();
    project.pages.push(shows);

    let mut hidden = Page::new("Secret", "secret");
    hidden.seo.noindex = true;
    hidden.show_in_menu = Some(false);
    hidden.sections = vec![section("RichText", json!({"text": "<p>Hidden</p>"}))];
    project.pages.push(hidden);

    project.page_groups.push(PageGroup {
        id: "g1".into(),
        name: "More".into(),
        slug: "more".into(),
        pages: vec![shows_id],
        show_in_menu: true,
        show_in_dropdown: true,
        show_sitemap: true,
        ..Default::default()
    });

    let mut post = BlogArticle::new("First post");
    post.status = "published".into();
    post.content = "Hello **world**.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n".into();
    post.author = "Brian".into();
    post.created_at = 1_700_000_000_000;
    post.updated_at = 1_700_086_400_000;
    post.tags = vec!["news".into()];
    project.blog_articles.push(post);
    let mut draft = BlogArticle::new("Work in progress");
    draft.content = "Not yet.".into();
    project.blog_articles.push(draft);
    project
}

fn published(project: &Project) -> Site {
    build(
        project,
        &BuildOptions {
            mode: Mode::Publish,
            year: Some(2026),
        },
    )
}

fn preview(project: &Project) -> Site {
    build(
        project,
        &BuildOptions {
            mode: Mode::Preview,
            year: Some(2026),
        },
    )
}

fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

#[test]
fn writes_every_page_and_asset() {
    let site = published(&sample());
    let files: Vec<&str> = site.files.keys().map(String::as_str).collect();
    assert_eq!(
        files,
        [
            "404.html",
            "assets/site.css",
            "assets/site.js",
            "blog/first-post/index.html",
            "blog/index.html",
            "index.html",
            "robots.txt",
            "secret/index.html",
            "shows/index.html",
            "sitemap.xml",
        ]
    );
}

#[test]
fn head_carries_the_seo_tags() {
    let site = published(&sample());
    let home = site.text("index.html").unwrap();
    assert!(home.starts_with("<!DOCTYPE html><html lang=\"en\">"));
    assert!(home.contains("<title>Struk Show</title>"));
    assert!(home.contains(
        "<meta name=\"description\" content=\"Concerts, music and stories from the Struk family.\">"
    ));
    assert!(home.contains("<link rel=\"canonical\" href=\"https://example.com/\">"));
    assert!(home.contains("<meta property=\"og:title\" content=\"Struk Show\">"));
    assert!(home.contains("<meta property=\"og:url\" content=\"https://example.com/\">"));
    assert!(home.contains("<meta name=\"twitter:card\" content=\"summary\">"));
    assert!(
        home.contains("<meta name=\"robots\" content=\"index, follow, max-image-preview:large\">")
    );
    assert!(home.contains("\"@type\":\"WebSite\""));
    assert!(home.contains("<meta name=\"viewport\""));

    let shows = site.text("shows/index.html").unwrap();
    assert!(shows.contains("<title>Shows | Struk Show</title>"));
    assert!(shows.contains(
        "content=\"Every upcoming show of the Struk Show, with dates, places and tickets.\""
    ));
    assert!(shows.contains("<link rel=\"canonical\" href=\"https://example.com/shows/\">"));
    assert!(shows.contains("\"@type\":\"WebPage\""));

    let secret = site.text("secret/index.html").unwrap();
    assert!(secret.contains("<meta name=\"robots\" content=\"noindex, nofollow\">"));
    assert!(!secret.contains("rel=\"canonical\""));
}

#[test]
fn description_falls_back_to_the_page_text() {
    let mut project = sample();
    project.pages[1].seo.description.clear();
    let site = published(&project);
    let shows = site.text("shows/index.html").unwrap();
    assert!(
        shows.contains("<meta name=\"description\" content=\"On tour. Dates below"),
        "{shows}"
    );
}

#[test]
fn every_page_has_exactly_one_h1() {
    let site = published(&sample());
    for (path, bytes) in &site.files {
        if path.ends_with(".html") {
            let html = std::str::from_utf8(bytes).unwrap();
            assert_eq!(count(html, "<h1"), 1, "{path}");
            assert!(html.contains("<main id=\"content\""), "{path}");
            assert!(html.contains("class=\"skip-link\""), "{path}");
        }
    }
    let secret = site.text("secret/index.html").unwrap();
    assert!(secret.contains("<h1 class=\"visually-hidden\">Secret</h1>"));
}

#[test]
fn sections_render() {
    let site = published(&sample());
    let home = site.text("index.html").unwrap();
    assert!(home.contains("<section class=\"title-slide dark\">"));
    assert!(home.contains("<h1>Welcome <em>home</em></h1>"));
    assert!(home.contains("src=\"/uploads/hero.jpg\" alt=\"Welcome home\""));
    assert!(home.contains("loading=\"eager\" fetchpriority=\"high\""));
    assert!(home.contains("<a href=\"/shows/\" class=\"btn\">Shows</a>"));
    assert!(home.contains("<a href=\"https://t.example\" class=\"link\" target=\"_blank\" rel=\"noopener\">Tickets</a>"));
    assert!(home.contains("style=\"transform:translate(10px,0px)\""));
    assert!(home.contains("<h3 class=\"heading\">One</h3>"));
    assert!(home.contains("src=\"/uploads/two.svg\" alt=\"Two\" class=\"icon\" loading=\"lazy\""));
    assert!(home.contains("aria-label=\"4/5\">★★★★☆</span>"));
    assert_eq!(count(home, "class=\"carousel-item\""), 2);

    let shows = site.text("shows/index.html").unwrap();
    assert!(shows.contains("<h1 class=\"heading\">On tour</h1>"));
    assert!(shows.contains("background-image:url(&quot;/uploads/a(1).jpg&quot;)"));
    assert!(shows.contains("min-height:70vh"));
    assert!(shows.contains("src=\"https://www.youtube-nocookie.com/embed/abc_123-X\""));
    assert!(shows.contains("<iframe title=\"Trailer\" loading=\"lazy\""));
    assert!(shows.contains("alt=\"Radio One\""));
    assert!(shows.contains("<span class=\"count\">120</span>"));
    assert!(shows.contains("top:20%;left:0%;transform:rotate(12deg) scale(1);opacity:1;"));
    assert!(shows.contains("<h2>About</h2><p>Body</p>"));
    assert!(shows.contains("<figcaption>Live</figcaption>"));
    assert!(shows.contains("<div id=\"custom\">raw</div>"));
    assert!(
        !shows.contains("Mystery"),
        "unknown kinds are left out of a published site"
    );
}

#[test]
fn menu_groups_and_footer() {
    let site = published(&sample());
    let home = site.text("index.html").unwrap();
    assert!(home.contains("<li><a href=\"/\" aria-current=\"page\">Home</a></li>"));
    assert!(home.contains("<details class=\"dropdown\"><summary>More</summary><ul><li><a href=\"/shows/\">Shows</a></li></ul></details>"));
    assert!(!home.contains("href=\"/secret/\""));
    assert!(home.contains("<li><a href=\"/blog/\">Blog</a></li>"));
    assert!(home.contains("<a href=\"https://instagram.com/x\" rel=\"me noopener\">Instagram</a>"));
    assert!(home.contains("© 2026 Struk Show"));
    assert!(home.contains("<nav class=\"footer-sitemap\""));
}

#[test]
fn blog_pages() {
    let site = published(&sample());
    let index = site.text("blog/index.html").unwrap();
    assert!(index.contains("<a href=\"/blog/first-post/\">First post</a>"));
    assert!(!index.contains("Work in progress"));
    let post = site.text("blog/first-post/index.html").unwrap();
    assert!(post.contains("<title>First post | Struk Show</title>"));
    assert!(post.contains("<strong>world</strong>"));
    assert!(post.contains("<table>"));
    assert!(post.contains("<time datetime=\"2023-11-14\">"));
    assert!(post.contains("\"@type\":\"BlogPosting\""));
    assert!(post.contains("\"datePublished\":\"2023-11-14\""));
    assert!(post.contains("\"dateModified\":\"2023-11-15\""));
    assert!(post.contains("<meta property=\"og:type\" content=\"article\">"));
    assert!(
        post.contains("<meta name=\"description\" content=\"Hello world. a b 1 2\">"),
        "{}",
        &post[..600]
    );
}

#[test]
fn blog_can_be_switched_off() {
    let mut project = sample();
    project
        .extensions
        .insert("blog-extension-enabled".into(), json!(false));
    let site = published(&project);
    assert!(site.text("blog/index.html").is_none());
    assert!(!site.text("index.html").unwrap().contains("/blog/"));
}

#[test]
fn sitemap_and_robots() {
    let site = published(&sample());
    let sitemap = site.text("sitemap.xml").unwrap();
    assert!(sitemap.contains("<loc>https://example.com/</loc>"));
    assert!(sitemap.contains("<loc>https://example.com/shows/</loc>"));
    assert!(sitemap.contains("<loc>https://example.com/blog/first-post/</loc>"));
    assert!(sitemap.contains("<lastmod>2023-11-15</lastmod>"));
    assert!(!sitemap.contains("secret"));
    assert!(!sitemap.contains("404"));
    assert_eq!(
        site.text("robots.txt").unwrap(),
        "User-agent: *\nAllow: /\n\nSitemap: https://example.com/sitemap.xml\n"
    );
}

#[test]
fn without_a_domain_there_is_no_sitemap_or_canonical() {
    let mut project = sample();
    project.settings.domain.clear();
    let site = published(&project);
    assert!(site.text("sitemap.xml").is_none());
    assert_eq!(
        site.text("robots.txt").unwrap(),
        "User-agent: *\nAllow: /\n"
    );
    assert!(!site
        .text("index.html")
        .unwrap()
        .contains("rel=\"canonical\""));
}

#[test]
fn languages_get_their_own_addresses() {
    let mut project = sample();
    project
        .settings
        .languages
        .push(Language::new("sk", "Slovak"));
    let site = published(&project);
    let shows_sk = site.text("sk/shows/index.html").unwrap();
    assert!(shows_sk.starts_with("<!DOCTYPE html><html lang=\"sk\">"));
    assert!(shows_sk.contains("<title>Koncerty | Struk Show</title>"));
    assert!(shows_sk.contains("<link rel=\"canonical\" href=\"https://example.com/sk/shows/\">"));
    assert!(shows_sk
        .contains("<link rel=\"alternate\" hreflang=\"en\" href=\"https://example.com/shows/\">"));
    assert!(shows_sk.contains(
        "<link rel=\"alternate\" hreflang=\"x-default\" href=\"https://example.com/shows/\">"
    ));
    assert!(shows_sk.contains(
        "<link rel=\"alternate\" hreflang=\"sk\" href=\"https://example.com/sk/shows/\">"
    ));
    assert!(shows_sk.contains(">Preskočiť na obsah</a>"));
    assert!(shows_sk.contains("<a href=\"/shows/\" hreflang=\"en\" lang=\"en\">EN</a>"));
    assert!(site.text("sk/index.html").is_some());
    assert!(site.text("sk/blog/first-post/index.html").is_some());
    let sitemap = site.text("sitemap.xml").unwrap();
    assert!(sitemap.contains(
        "<xhtml:link rel=\"alternate\" hreflang=\"sk\" href=\"https://example.com/sk/shows/\"/>"
    ));
}

#[test]
fn preview_shows_drafts_and_is_never_indexed() {
    let project = sample();
    let site = preview(&project);
    let home = site.text("index.html").unwrap();
    assert!(home.contains("<meta name=\"robots\" content=\"noindex, nofollow\">"));
    assert!(site
        .text("blog/work-in-progress/index.html")
        .unwrap()
        .contains("class=\"draft\""));
    assert!(site
        .text("shows/index.html")
        .unwrap()
        .contains("Unknown section type: Mystery"));
    assert!(home.contains("<script src=\"/__tables/preview.js\" defer></script>"));
    assert!(site
        .text("__tables/preview.js")
        .unwrap()
        .contains("EventSource"));
    let live = published(&project);
    assert!(live.text("__tables/preview.js").is_none());
    assert!(!live.text("index.html").unwrap().contains("__tables"));
}

#[test]
fn text_is_escaped_where_it_is_not_markup() {
    let mut project = sample();
    project.settings.site_name = "A <b> & \"C\"".into();
    project.pages[1].title = "</title><script>alert(1)</script>".into();
    project.pages[1].seo.description = "\"><script>x</script>".into();
    let site = published(&project);
    let shows = site.text("shows/index.html").unwrap();
    assert!(!shows.contains("<script>alert(1)</script>"));
    assert!(!shows.contains("<script>x</script>"));
    assert!(shows.contains("A &lt;b&gt; &amp; &quot;C&quot;"));
    assert_eq!(
        count(shows, "</script>"),
        3,
        "the site script and two structured data blocks"
    );
}

#[test]
fn resolve_finds_pages_the_way_a_static_host_does() {
    let site = published(&sample());
    assert_eq!(site.resolve("/").unwrap().0, "index.html");
    assert_eq!(site.resolve("/shows/").unwrap().0, "shows/index.html");
    assert_eq!(site.resolve("/shows").unwrap().0, "shows/index.html");
    assert_eq!(site.resolve("/shows/?x=1#y").unwrap().0, "shows/index.html");
    assert_eq!(
        site.resolve("/assets/site.css").unwrap().0,
        "assets/site.css"
    );
    assert_eq!(site.resolve("/404").unwrap().0, "404.html");
    assert!(site.resolve("/nope/").is_none());
}

#[test]
fn write_to_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    published(&sample()).write_to(dir.path()).unwrap();
    assert!(dir.path().join("index.html").is_file());
    assert!(dir.path().join("blog/first-post/index.html").is_file());
    assert!(dir.path().join("assets/site.css").is_file());
}

#[test]
fn empty_project_still_builds() {
    let site = published(&Project::default());
    assert!(site.text("404.html").is_some());
    assert!(site.text("index.html").is_none());
    assert!(site.text("robots.txt").is_some());
}

#[test]
fn audit_reports_what_needs_an_author() {
    let project = sample();
    let findings = seo::audit(&project);
    let messages: Vec<&str> = findings.iter().map(|f| f.message.as_str()).collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("/uploads/r2.png has no alternative text")),
        "{messages:?}"
    );
    assert!(!messages.iter().any(|m| m.contains("No domain")));
    assert!(findings
        .windows(2)
        .all(|pair| pair[0].severity >= pair[1].severity));
    assert!(
        !findings.iter().any(|f| f.path == "/secret/"),
        "pages kept out of search are not audited"
    );

    let mut bare = Project::starter("");
    bare.pages.push(Page::new("Home", "second"));
    let findings = seo::audit(&bare);
    let warnings: Vec<&str> = findings
        .iter()
        .filter(|f| f.severity == Severity::Warning)
        .map(|f| f.message.as_str())
        .collect();
    assert!(warnings.iter().any(|m| m.contains("No domain is set")));
    assert!(warnings.iter().any(|m| m.contains("The site has no name")));
    assert!(warnings.iter().any(|m| m.contains("The page is empty")));
    assert!(warnings.iter().any(|m| m.contains("has no description")));
}

#[test]
fn branding_and_the_wider_set_of_sections() {
    let mut project = sample();
    project.settings.theme.background = "#0e0e12".into();
    project.settings.theme.accent = "#0074e0".into();
    project.settings.theme.heading_font = "Outfit, sans-serif".into();
    project.settings.theme.radius = "0".into();
    project.pages[0].sections = vec![
        section(
            "Split",
            json!({"eyebrow": "My book", "heading": "Yes to life", "text": "<p>Body</p>",
                   "image": "/uploads/book.jpg", "alt": "The book", "imageSide": "left", "tone": "soft"}),
        ),
        section(
            "Cards",
            json!({"heading": "Acts", "columns": "2", "tone": "dark",
                   "cards": [{"heading": "Stage", "text": "<p>45 minutes</p>", "link": "/stage/"},
                             {"heading": "Close up", "image": "/uploads/c.jpg", "alt": "Cards"}]}),
        ),
        section(
            "Quote",
            json!({"text": "<p>Magic.</p>", "author": "A guest", "tone": "light"}),
        ),
        section(
            "Gallery",
            json!({"heading": "Photos", "images": [{"src": "/uploads/1.jpg", "alt": "One"},
                                                     {"src": "", "alt": "Skipped"}]}),
        ),
        section(
            "Contact",
            json!({"heading": "Booking", "tone": "accent",
                   "items": [{"label": "E-mail", "value": "a@b.sk", "link": "mailto:a@b.sk", "action": "Write"}]}),
        ),
        section(
            "Links",
            json!({"heading": "Media", "links": [{"label": "Podcast", "link": "https://p.example", "openAsPopup": true}]}),
        ),
        section("Cta", json!({"heading": "Follow along", "darkTheme": true})),
    ];
    let site = published(&project);
    let home = site.text("index.html").unwrap();

    assert!(home.contains("<style>:root{--color-bg:#0e0e12;"));
    assert!(home.contains("--color-accent:#0074e0"));
    assert!(home.contains("--font-heading:Outfit, sans-serif"));
    assert!(home.contains("--radius:0px"));

    assert!(home.contains("class=\"split flip tone-soft\""));
    assert!(home.contains("<p class=\"eyebrow\">My book</p>"));
    assert!(home.contains("alt=\"The book\""));
    assert!(home.contains("class=\"cards dark\""));
    assert!(home.contains("class=\"card-grid cols-2\""));
    assert!(home.contains("href=\"/stage/\""));
    assert!(home.contains("class=\"quote tone-light\""));
    assert!(home.contains("<figcaption>A guest</figcaption>"));
    assert_eq!(count(home, "/uploads/1.jpg"), 1);
    assert!(!home.contains("Skipped"));
    assert!(home.contains("class=\"contact tone-accent\""));
    assert!(home.contains("href=\"mailto:a@b.sk\""));
    assert!(home.contains("aria-label=\"Media\""));
    assert!(home.contains("target=\"_blank\" rel=\"noopener\""));
    assert!(
        home.contains("class=\"cta dark\""),
        "the old dark switch still works"
    );
    assert_eq!(count(home, "<h1"), 1);

    let plain = published(&sample());
    assert!(!plain.text("index.html").unwrap().contains("<style>:root"));
}

/// A site shaped like a portfolio with documentation: pages under pages,
/// search, a full footer and the navigation sections.
fn portfolio() -> Project {
    let mut project = sample();
    project.settings.search = true;
    project.settings.footer.text = "A notebook.".into();
    project.settings.footer.show_pages = true;
    project.settings.footer.note = "No cookies.".into();
    project.settings.footer.columns = vec![tables_core::FooterColumn {
        heading: "Elsewhere".into(),
        links: vec![
            tables_core::FooterLink {
                label: "GitHub".into(),
                link: "https://github.com/x".into(),
            },
            tables_core::FooterLink::default(),
        ],
    }];
    let mut projects = Page::new("Projects", "projects");
    projects.sections = vec![
        section(
            "TitleSlide",
            json!({"heading": "Projects", "breadcrumbs": true}),
        ),
        section(
            "Finder",
            json!({"items": [
                       {"heading": "One", "text": "<p>First</p>", "tags": "Software, Rust", "link": "/projects/one/"},
                       {"heading": "Two", "tags": "Hardware, Rust", "image": "/uploads/two.jpg"}],
                   "groups": [{"label": "Field", "tags": "Software, Hardware, Unused", "hint": "Pick one."}]}),
        ),
    ];
    let mut one = Page::new("One", "one");
    one.parent = projects.id.clone();
    one.sections = vec![
        section(
            "Split",
            json!({"heading": "One", "breadcrumbs": true, "image": "/uploads/one.jpg", "alt": "One"}),
        ),
        section(
            "Facts",
            json!({"columns": [
                {"label": "Fields", "tags": "Software, C & C++", "link": "/projects/"},
                {"label": "Tools", "tags": "Blender"},
                {"label": "Year", "tags": "2026", "asText": true}]}),
        ),
    ];
    let mut guide = Page::new("Guide", "guide");
    guide.parent = projects.id.clone();
    guide.sections = vec![section(
        "Doc",
        json!({"markdown": "# Guide\n\nIntro.\n\n## Set up\n\nText.\n\n### Details\n\nMore.\n\n## Set up\n\nAgain.\n",
               "sidebar": true, "pager": true, "breadcrumbs": true}),
    )];
    let mut map = Page::new("Map", "map");
    map.sections = vec![section(
        "SiteMap",
        json!({"heading": "Map", "includeBlog": true}),
    )];
    project.pages.extend([projects, one, guide, map]);
    project
}

#[test]
fn pages_under_pages_get_nested_addresses_and_breadcrumbs() {
    let site = published(&portfolio());
    let one = site.text("projects/one/index.html").unwrap();
    assert!(one.contains("<link rel=\"canonical\" href=\"https://example.com/projects/one/\">"));
    assert!(one.contains(
        "<nav class=\"crumbs\" aria-label=\"Breadcrumbs\"><ol><li><a href=\"/\">Home</a></li>\
         <li><a href=\"/projects/\">Projects</a></li><li><span aria-current=\"page\">One</span></li></ol></nav>"
    ));
    assert!(one.contains("\"@type\":\"BreadcrumbList\""));
    assert!(one.contains(
        "\"item\":\"https://example.com/projects/one/\",\"name\":\"One\",\"position\":3"
    ));
    assert!(site
        .text("sitemap.xml")
        .unwrap()
        .contains("https://example.com/projects/one/"));
    let home = site.text("index.html").unwrap();
    assert!(
        !home.contains("BreadcrumbList"),
        "the home page has no trail"
    );
}

#[test]
fn tag_columns_and_the_filtered_gallery() {
    let site = published(&portfolio());
    let one = site.text("projects/one/index.html").unwrap();
    assert!(one.contains("<dt>Fields</dt><dd class=\"tag-row\"><a class=\"tag\" href=\"/projects/?tag=Software\">Software</a>"));
    assert!(one.contains("href=\"/projects/?tag=C%20%26%20C%2B%2B\">C &amp; C++</a>"));
    assert!(one.contains("<span class=\"tag\">Blender</span>"));
    assert!(one.contains("<dd class=\"fact-text\">2026</dd>"));

    let list = site.text("projects/index.html").unwrap();
    assert!(list.contains("data-finder"));
    assert!(list
        .contains("<legend class=\"finder-label\">Field</legend><p class=\"hint\">Pick one.</p>"));
    assert!(list.contains("value=\"Software\"><span>Software</span><i>1</i>"));
    assert!(
        !list.contains("Unused"),
        "a tag no card carries is not offered"
    );
    assert!(list.contains("<legend class=\"finder-label\">Other</legend>"));
    assert!(list.contains("value=\"Rust\"><span>Rust</span><i>2</i>"));
    assert!(list.contains("data-tags=\"Software|Rust\" data-text=\"one first software rust\""));
    assert_eq!(count(list, "<li class=\"card\""), 2);
    let missing: Vec<_> = seo::audit(&portfolio())
        .into_iter()
        .filter(|finding| finding.message.contains("/uploads/two.jpg"))
        .collect();
    assert_eq!(
        missing.len(),
        1,
        "a card picture without alternative text is reported"
    );
}

#[test]
fn documentation_has_contents_neighbours_and_a_pager() {
    let site = published(&portfolio());
    let guide = site.text("projects/guide/index.html").unwrap();
    assert_eq!(count(guide, "<h1"), 1);
    assert!(guide.contains("<h1 id=\"guide\">Guide</h1>"));
    assert!(guide.contains("<h2 id=\"set-up\">Set up</h2>"));
    assert!(guide.contains("<h2 id=\"set-up-2\">Set up</h2>"));
    assert!(guide.contains("<li data-depth=\"0\"><a href=\"#set-up\">Set up</a></li>"));
    assert!(guide.contains("<li data-depth=\"1\"><a href=\"#details\">Details</a></li>"));
    assert!(guide.contains("<summary>Projects</summary>"));
    assert!(guide.contains("<a href=\"/projects/guide/\" aria-current=\"page\">Guide</a>"));
    assert!(guide.contains("<a class=\"prev\" href=\"/projects/one/\" rel=\"prev\">"));
    assert!(!guide.contains("class=\"next\""));
    assert!(guide.contains("<meta name=\"description\" content=\"Guide Intro."));
}

#[test]
fn search_footer_and_site_map() {
    let project = portfolio();
    let site = published(&project);
    let home = site.text("index.html").unwrap();
    assert_eq!(
        count(home, "data-search-open"),
        2,
        "in the header and in the footer"
    );
    assert!(home.contains("<dialog class=\"site-search\" id=\"site-search\" aria-label=\"Search\" data-index=\"/search.json\""));
    assert!(home.contains("<p class=\"footer-text\">A notebook.</p>"));
    assert!(home.contains("<h2>Pages</h2><ul><li><a href=\"/\">Home</a></li>"));
    assert!(home.contains("<h2>Elsewhere</h2><ul><li><a href=\"https://github.com/x\" rel=\"noopener\">GitHub</a></li></ul>"));
    assert!(home.contains("No cookies. · <a href=\"#content\">Back to top ↑</a>"));

    let index: serde_json::Value = serde_json::from_str(site.text("search.json").unwrap()).unwrap();
    let entries = index.as_array().unwrap();
    let guide = entries
        .iter()
        .find(|entry| entry["u"] == "/projects/guide/")
        .unwrap();
    assert_eq!(guide["t"], "Guide");
    assert!(guide["b"].as_str().unwrap().contains("Set up"));
    assert!(entries.iter().all(|entry| entry["u"] != "/404.html"));

    let map = site.text("map/index.html").unwrap();
    assert!(map.contains(
        "<a href=\"/projects/\">Projects</a><ul><li><a href=\"/projects/one/\">One</a></li>"
    ));

    let plain = published(&sample());
    assert!(plain.text("search.json").is_none());
    assert!(!plain.text("index.html").unwrap().contains("site-search"));
}
