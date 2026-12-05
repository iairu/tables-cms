//! Rendering of page sections.
//!
//! Each section kind of the earlier Svelte site has a renderer here, plus
//! three plain kinds (`RichText`, `Image`, `Html`) for content that does not
//! fit the others. Text fields may hold HTML written in the editor; it is
//! output as it is, because the author of the site is the one who wrote it.

use maud::{html, Markup, PreEscaped};
use serde_json::Value;
use tables_core::Section;

use crate::i18n::{t, Phrase};
use crate::text::plain_text;
use crate::{Context, Mode};

/// What the sections of one page share while they render.
#[derive(Default)]
pub struct PageState {
    /// Whether the page's one `<h1>` has been written.
    pub h1_used: bool,
    /// Whether an image has been written; the first one loads eagerly.
    pub image_used: bool,
}

/// The section kinds this generator renders.
pub const KINDS: &[&str] = &[
    "TitleSlide",
    "Slide",
    "Boxes",
    "Infobar",
    "Flies",
    "Video",
    "Ranking",
    "References",
    "Reviews",
    "Slideshow",
    "RichText",
    "Image",
    "Html",
    "Split",
    "Cards",
    "Quote",
    "Gallery",
    "Contact",
    "Links",
    "Cta",
];

/// Renders the sections of a page, top to bottom.
pub fn render_sections(ctx: &Context, sections: &[Section], state: &mut PageState) -> Markup {
    html! {
        @for section in sections {
            (render_section(ctx, section, state))
        }
    }
}

fn render_section(ctx: &Context, section: &Section, state: &mut PageState) -> Markup {
    match section.kind.as_str() {
        "TitleSlide" => title_slide(section, state),
        "Slide" => slide(section, state),
        "Boxes" => boxes(section, state),
        "Infobar" => infobar(section, state),
        "Flies" => flies(section),
        "Video" => video(section),
        "Ranking" => ranking(section),
        "References" => references(section),
        "Reviews" => reviews(ctx, section),
        "Slideshow" => slideshow(ctx, section, state),
        "RichText" => rich_text(section, state),
        "Image" => image(section, state),
        "Html" => html! { (PreEscaped(section.text("html"))) },
        "Split" => split(section, state),
        "Cards" => cards(section, state),
        "Quote" => quote(section),
        "Gallery" => gallery(ctx, section, state),
        "Contact" => contact(section, state),
        "Links" => links(section),
        "Cta" => cta(section, state),
        other => {
            if ctx.mode == Mode::Preview {
                html! { section.unknown-section { p { "Unknown section type: " (other) } } }
            } else {
                html! {}
            }
        }
    }
}

// Field access on the JSON objects inside list fields.

fn s<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn b(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// A number written as a number or as numeric text.
fn n(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
    .filter(|number: &f64| number.is_finite())
}

/// The tone of a section: `light`, `soft`, `dark`, `accent`, or nothing for
/// the page's own colours. Sections from before tones existed carry a dark
/// switch instead.
pub fn tone(section: &Section) -> &'static str {
    match section.text("tone") {
        "light" => "light",
        "soft" => "soft",
        "dark" => "dark",
        "accent" => "accent",
        _ if section.flag("darkTheme") || section.flag("darkMode") => "dark",
        _ => "",
    }
}

/// The classes of a section: its own and the one of its tone.
fn band(class: &str, section: &Section) -> String {
    let tone = match tone(section) {
        "light" => " tone-light",
        "soft" => " tone-soft",
        "dark" => " dark",
        "accent" => " tone-accent",
        _ => "",
    };
    format!("{}{tone}", class.trim())
}

/// A CSS `url()` for a background image, safe inside a style attribute.
fn css_url(url: &str) -> String {
    let safe: String = url
        .chars()
        .filter(|c| !matches!(c, '"' | '\\' | '\n' | '\r'))
        .collect();
    format!("url(\"{safe}\")")
}

/// A CSS colour as the author wrote it, minus anything that could end the
/// declaration.
pub(crate) fn css_value(value: &str) -> String {
    value
        .chars()
        .filter(|c| !matches!(c, ';' | '{' | '}' | '"' | '\\' | '<' | '>'))
        .collect()
}

/// An `<img>` that tells the browser how to load it: the first image of a
/// page eagerly (it is likely the largest paint), the rest lazily.
fn img(state: &mut PageState, src: &str, alt: &str, class: &str, style: &str) -> Markup {
    let first = !state.image_used;
    state.image_used = true;
    html! {
        img src=(src) alt=(alt) class=[some(class)] style=[some(style)]
            loading=(if first { "eager" } else { "lazy" })
            fetchpriority=[first.then_some("high")]
            decoding="async";
    }
}

fn some(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// The page's single `<h1>` the first time, an `<h2>` after that.
fn heading(state: &mut PageState, class: &str, content: &str) -> Markup {
    let first = !state.h1_used;
    state.h1_used = true;
    html! {
        @if first {
            h1 class=[some(class)] { (PreEscaped(content)) }
        } @else {
            h2 class=[some(class)] { (PreEscaped(content)) }
        }
    }
}

fn buttons(list: &[Value], button_class: &str, link_class: &str) -> Markup {
    html! {
        @if !list.is_empty() {
            p.buttons {
                @for button in list {
                    @let popup = b(button, "openAsPopup");
                    a href=(s(button, "link"))
                        class=(if b(button, "showAsButton") { button_class } else { link_class })
                        target=[popup.then_some("_blank")]
                        rel=[popup.then_some("noopener")] {
                        @if !s(button, "icon").is_empty() {
                            span aria-hidden="true" { (s(button, "icon")) " " }
                        }
                        (s(button, "title"))
                    }
                }
            }
        }
    }
}

fn title_slide(section: &Section, state: &mut PageState) -> Markup {
    let align = match section.text("alignment") {
        "center" => "center",
        "right" => "right",
        _ => "left",
    };
    let cover = section.flag("scaleImageToWholeBackground");
    let mut style = String::new();
    let colour = section.text("backgroundColor");
    if !colour.is_empty() {
        style.push_str(&format!("background-color:{};", css_value(colour)));
    }
    let texture = section.text("backgroundTexture");
    if !texture.is_empty() {
        style.push_str(&format!("background-image:{};", css_url(texture)));
    }
    if let Some(height) = n(section.fields.get("minimalHeight")).filter(|h| *h > 0.0) {
        style.push_str(&format!("min-height:{height}vh;"));
    }
    let image = section.text("backgroundImage");
    let mobile_image = section.text("mobileBackgroundImage");
    let video = section.text("backgroundVideo");
    let opacity = n(section.fields.get("videoOpacity"))
        .unwrap_or(100.0)
        .clamp(0.0, 100.0)
        / 100.0;
    let alt = plain_text(section.text("heading"));
    let fit = if cover { "pic-img cover" } else { "pic-img" };
    html! {
        section class=(band("title-slide", section)) style=[some(&style)] {
            @if !image.is_empty() || !mobile_image.is_empty() || !video.is_empty() {
                div.pic.cover[cover || !video.is_empty()] {
                    @if !image.is_empty() {
                        @let class = if mobile_image.is_empty() { fit.to_string() } else { format!("{fit} hide-m") };
                        (img(state, image, &alt, &class, ""))
                    }
                    @if !mobile_image.is_empty() {
                        (img(state, mobile_image, &alt, &format!("{fit} hide-d"), ""))
                    }
                    @if !video.is_empty() {
                        video src=(video) autoplay loop muted playsinline aria-hidden="true"
                            style=(format!("opacity:{opacity}")) {}
                    }
                }
            }
            div class=(format!("content {align}")) {
                @if !section.text("heading").is_empty() {
                    @let class = if section.text("headingSize") == "big" { "big" } else { "" };
                    (heading(state, class, section.text("heading")))
                }
                @if !section.text("text").is_empty() {
                    div.text { (PreEscaped(section.text("text"))) }
                }
                (buttons(section.list("buttons"), "btn", "link"))
            }
        }
    }
}

fn slide(section: &Section, state: &mut PageState) -> Markup {
    let big = section.flag("largerSlide");
    let side = |name: &str, default_colour: &str| -> String {
        let field = |suffix: &str| format!("{name}{suffix}");
        let mut style = String::new();
        let colour = section.text(&field("BackgroundColor"));
        style.push_str(&format!(
            "background-color:{};",
            css_value(if colour.is_empty() {
                default_colour
            } else {
                colour
            })
        ));
        let image = section.text(&field("BackgroundImage"));
        if !image.is_empty() {
            style.push_str(&format!("background-image:{};", css_url(image)));
        }
        let fit_key = if name == "left" {
            "fitLeftBackground"
        } else {
            "fitRightBackground"
        };
        style.push_str(if section.flag(fit_key) {
            "background-size:contain;"
        } else {
            "background-size:cover;"
        });
        let height_key = if name == "left" {
            "minimalLeftHeight"
        } else {
            "minimalRightHeight"
        };
        let height = n(section.fields.get(height_key))
            .filter(|h| *h > 0.0)
            .unwrap_or(if big { 70.0 } else { 30.0 });
        style.push_str(&format!("min-height:{height}vh;"));
        style
    };
    let left_style = side("left", "#f4f4f4");
    let right_style = side("right", "#ffffff");
    html! {
        section.slide.reorder-m[section.flag("switchOrderOnMobile")] {
            div.left.dark[section.flag("leftDarkTheme")].hide-m[section.flag("hideLeftOnMobile")]
                style=(left_style) {
                @if !section.text("leftHeading").is_empty() {
                    (heading(state, "heading", section.text("leftHeading")))
                }
                @if !section.text("leftText").is_empty() {
                    div.text { (PreEscaped(section.text("leftText"))) }
                }
                (buttons(section.list("leftButtons"), "btn", "link"))
            }
            div.right.dark[section.flag("rightDarkTheme")].hide-m[section.flag("hideRightOnMobile")]
                style=(right_style) {
                @if !section.text("rightHeading").is_empty() {
                    (heading(state, "heading", section.text("rightHeading")))
                }
                @if !section.text("rightText").is_empty() {
                    div.text { (PreEscaped(section.text("rightText"))) }
                }
                (buttons(section.list("rightButtons"), "btn", "link"))
            }
        }
    }
}

fn background_style(section: &Section) -> String {
    let image = section.text("backgroundImage");
    if image.is_empty() {
        String::new()
    } else {
        format!("background-image:{};", css_url(image))
    }
}

fn boxes(section: &Section, state: &mut PageState) -> Markup {
    let list = section.list("boxes");
    let style = background_style(section);
    html! {
        section class=(band("boxes", section)) style=[some(&style)] {
            @if !list.is_empty() {
                div.wrapper {
                    @for item in list {
                        @let dx = n(item.get("horizontalAdjustment")).unwrap_or(0.0);
                        @let dy = n(item.get("verticalAdjustment")).unwrap_or(0.0);
                        @let shift = if dx != 0.0 || dy != 0.0 {
                            format!("transform:translate({dx}px,{dy}px)")
                        } else {
                            String::new()
                        };
                        div.box style=[some(&shift)] {
                            @if !s(item, "heading").is_empty() {
                                h3.heading { (PreEscaped(s(item, "heading"))) }
                            }
                            @if !s(item, "subheading").is_empty() {
                                p.subheading { (PreEscaped(s(item, "subheading"))) }
                            }
                            @if !s(item, "icon").is_empty() {
                                (img(state, s(item, "icon"), &plain_text(s(item, "heading")), "icon", ""))
                            }
                            @if !s(item, "text").is_empty() {
                                div.text { (PreEscaped(s(item, "text"))) }
                            }
                            @if !s(item, "lowerCornerText").is_empty() {
                                p.corner { (PreEscaped(s(item, "lowerCornerText"))) }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn infobar(section: &Section, state: &mut PageState) -> Markup {
    html! {
        section class=(band("infobar", section)) {
            @if !section.text("logo").is_empty() {
                (img(state, section.text("logo"), "", "logo", ""))
            } @else if !section.text("alternativeIcon").is_empty() {
                span.icon aria-hidden="true" { i class=(section.text("alternativeIcon")) {} }
            }
            @if !section.text("text").is_empty() {
                div.text { (PreEscaped(section.text("text"))) }
            }
            (buttons(section.list("buttons"), "btn small", "link small"))
        }
    }
}

/// Decorative images floating over the section below.
fn flies(section: &Section) -> Markup {
    let blend = css_value(section.text("blendMode"));
    let mut style = String::new();
    if section.flag("hideOverflow") {
        style.push_str("overflow:hidden;");
    }
    if !blend.is_empty() {
        style.push_str(&format!("mix-blend-mode:{blend};"));
    }
    html! {
        section.flies aria-hidden="true" {
            div.overlay style=[some(&style)] {
                @for fly in section.list("flies") {
                    @if !s(fly, "backgroundImage").is_empty() {
                        @let css = fly_style(fly);
                        // Decoration only, so the alternative text stays empty
                        // and screen readers pass over it.
                        img.fly.hide-m[!b(fly, "showOnMobile")] src=(s(fly, "backgroundImage"))
                            alt="" style=(css) loading="lazy" decoding="async";
                    }
                }
            }
        }
    }
}

fn fly_style(fly: &Value) -> String {
    let edge = n(fly.get("marginFromEdge")).unwrap_or(0.0);
    let side = if b(fly, "stickToRightSide") {
        "right"
    } else {
        "left"
    };
    let top = n(fly.get("marginFromTop")).unwrap_or(0.0);
    let rotation = n(fly.get("rotation")).unwrap_or(0.0);
    let scale = n(fly.get("scalingFactor"))
        .filter(|f| *f > 0.0)
        .unwrap_or(1.0);
    let opacity = n(fly.get("transparency"))
        .filter(|o| *o > 0.0)
        .unwrap_or(100.0);
    format!(
        "top:{top}%;{side}:{edge}%;transform:rotate({rotation}deg) scale({scale});opacity:{};",
        opacity.clamp(0.0, 100.0) / 100.0
    )
}

/// The embed address for a YouTube link, without tracking cookies.
pub fn youtube_embed(url: &str) -> Option<String> {
    let id = if let Some(rest) = url.split("youtu.be/").nth(1) {
        rest
    } else if let Some(rest) = url.split("youtube.com/embed/").nth(1) {
        rest
    } else if let Some(rest) = url.split("youtube-nocookie.com/embed/").nth(1) {
        rest
    } else if url.contains("youtube.com/watch") {
        url.split(['?', '&'])
            .find_map(|part| part.strip_prefix("v="))?
    } else {
        return None;
    };
    let id: String = id
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    (!id.is_empty()).then(|| format!("https://www.youtube-nocookie.com/embed/{id}"))
}

fn video(section: &Section) -> Markup {
    let theme = section.text("specialTheme");
    let autoplay = theme.contains("autoplay");
    let title = if section.text("videoTitle").is_empty() {
        "Video"
    } else {
        section.text("videoTitle")
    };
    let embed = youtube_embed(section.text("youtubeUrl"));
    let local = section.text("localVideo");
    let opacity = n(section.fields.get("videoOpacity"))
        .unwrap_or(100.0)
        .clamp(0.0, 100.0)
        / 100.0;
    html! {
        section.video.span[theme.contains("fullwidth")].embedded[theme.contains("embedded")]
            .immersive[theme.contains("iphone")] {
            @if let Some(embed) = embed {
                div.frame {
                    iframe title=(title) loading="lazy" allowfullscreen
                        src=(format!("{embed}{}", if autoplay { "?autoplay=1&mute=1&loop=1" } else { "" }))
                        allow="accelerometer; autoplay; encrypted-media; gyroscope; picture-in-picture" {}
                }
            } @else if !local.is_empty() {
                video src=(local) title=(title) playsinline preload="metadata"
                    style=(format!("opacity:{opacity}"))
                    muted[autoplay] loop[autoplay] autoplay[autoplay] controls[!autoplay]
                    data-autoplay=[autoplay.then_some("")] {}
            }
        }
    }
}

fn ranking(section: &Section) -> Markup {
    let ranks = section.list("ranks");
    let style = background_style(section);
    html! {
        section class=(band("ranking", section)) style=[some(&style)] {
            @if !ranks.is_empty() {
                ul.content {
                    @for rank in ranks {
                        li {
                            span.count { (PreEscaped(s(rank, "heading"))) }
                            " "
                            span.name { (PreEscaped(s(rank, "subheading"))) }
                        }
                    }
                }
            }
        }
    }
}

/// A strip of reference logos. The list is written twice so the strip can
/// scroll without a gap; the second copy is hidden from screen readers.
fn references(section: &Section) -> Markup {
    let images = section.list("images");
    let one = |image: &Value, hidden: bool| {
        let width = n(image.get("width")).filter(|w| *w > 0.0).unwrap_or(150.0);
        let height = n(image.get("height")).filter(|h| *h > 0.0).unwrap_or(70.0);
        html! {
            img src=(s(image, "imageUrl")) alt=(if hidden { "" } else { s(image, "altText") })
                width=(width) height=(height) loading="lazy" decoding="async";
        }
    };
    html! {
        section class=(band("references", section)) {
            @if !images.is_empty() {
                div.track {
                    div.set { @for image in images { (one(image, false)) } }
                    div.set aria-hidden="true" { @for image in images { (one(image, true)) } }
                }
            }
        }
    }
}

fn carousel_buttons(ctx: &Context, count: usize) -> Markup {
    html! {
        @if count > 1 {
            button.carousel-prev type="button" aria-label=(t(Phrase::Previous, ctx.lang)) hidden { "«" }
            button.carousel-next type="button" aria-label=(t(Phrase::Next, ctx.lang)) hidden { "»" }
        }
    }
}

fn reviews(ctx: &Context, section: &Section) -> Markup {
    let list = section.list("reviews");
    html! {
        section class=(band("reviews carousel", section)) aria-roledescription="carousel" {
            div.carousel-track tabindex="0" {
                @for review in list {
                    figure.carousel-item {
                        @if !s(review, "text").is_empty() {
                            blockquote { (PreEscaped(s(review, "text"))) }
                        }
                        figcaption {
                            @if !s(review, "author").is_empty() {
                                span.author { "~ " (s(review, "author")) }
                            }
                            @if let Some(stars) = n(review.get("stars")).map(|n| n.clamp(0.0, 5.0) as usize).filter(|n| *n > 0) {
                                span.stars role="img" aria-label=(format!("{stars}/5")) {
                                    (("★".repeat(stars))) (("☆".repeat(5 - stars)))
                                }
                            }
                        }
                    }
                }
            }
            (carousel_buttons(ctx, list.len()))
        }
    }
}

fn slideshow(ctx: &Context, section: &Section, state: &mut PageState) -> Markup {
    let slides = section.list("slides");
    let min = n(section.fields.get("minHeight"))
        .filter(|h| *h > 0.0)
        .unwrap_or(30.0);
    let max = n(section.fields.get("maxHeight"))
        .filter(|h| *h > 0.0)
        .unwrap_or(70.0);
    html! {
        section.slideshow.carousel aria-roledescription="carousel"
            style=(format!("min-height:{min}vh;max-height:{max}vh")) {
            div.carousel-track tabindex="0" {
                @for item in slides {
                    div.carousel-item {
                        @if !s(item, "backgroundImage").is_empty() {
                            (img(state, s(item, "backgroundImage"), &plain_text(s(item, "heading")), "slide-bg", ""))
                        }
                        div.slide-content {
                            @if !s(item, "heading").is_empty() {
                                h2 { (PreEscaped(s(item, "heading"))) }
                            }
                            @if !s(item, "text").is_empty() {
                                div.text { (PreEscaped(s(item, "text"))) }
                            }
                        }
                    }
                }
            }
            (carousel_buttons(ctx, slides.len()))
        }
    }
}

fn rich_text(section: &Section, state: &mut PageState) -> Markup {
    html! {
        section class=(band("rich-text", section)) {
            div.prose {
                @if !section.text("heading").is_empty() {
                    (heading(state, "", section.text("heading")))
                }
                (PreEscaped(section.text("text")))
            }
        }
    }
}

fn image(section: &Section, state: &mut PageState) -> Markup {
    let src = section.text("src");
    html! {
        @if !src.is_empty() {
            section class=(band("image", section)) {
                figure {
                    (img(state, src, section.text("alt"), "", ""))
                    @if !section.text("caption").is_empty() {
                        figcaption { (PreEscaped(section.text("caption"))) }
                    }
                }
            }
        }
    }
}

/// A picture beside text: an introduction, a product, a way to get in touch.
fn split(section: &Section, state: &mut PageState) -> Markup {
    let image = section.text("image");
    let flip = section.text("imageSide") == "left";
    let shape = match section.text("imageShape") {
        "square" => "square",
        "portrait" => "portrait",
        "wide" => "wide",
        _ => "",
    };
    let class = if flip { "split flip" } else { "split" };
    html! {
        section class=(band(class, section)) {
            div.wrap.split-grid {
                div.split-text {
                    @if !section.text("eyebrow").is_empty() {
                        p.eyebrow { (section.text("eyebrow")) }
                    }
                    @if !section.text("heading").is_empty() {
                        (heading(state, "", section.text("heading")))
                    }
                    @if !section.text("text").is_empty() {
                        div.text { (PreEscaped(section.text("text"))) }
                    }
                    (buttons(section.list("buttons"), "btn", "link"))
                    @if !section.text("note").is_empty() {
                        div.note { (PreEscaped(section.text("note"))) }
                    }
                }
                @if !image.is_empty() {
                    div class=(format!("split-picture {shape}").trim_end()) {
                        (img(state, image, section.text("alt"), "", ""))
                    }
                }
            }
        }
    }
}

/// A grid of cards, each with a picture, a heading, text and a link.
fn cards(section: &Section, state: &mut PageState) -> Markup {
    let items = section.list("cards");
    let columns = match section.text("columns") {
        "2" => "cols-2",
        "4" => "cols-4",
        _ => "cols-3",
    };
    html! {
        section class=(band("cards", section)) {
            div.wrap {
                @if !section.text("heading").is_empty() {
                    (heading(state, "center", section.text("heading")))
                }
                @if !section.text("text").is_empty() {
                    div.intro { (PreEscaped(section.text("text"))) }
                }
                @if !items.is_empty() {
                    ul class=(format!("card-grid {columns}")) {
                        @for item in items {
                            li.card {
                                @if !s(item, "image").is_empty() {
                                    (img(state, s(item, "image"), s(item, "alt"), "", ""))
                                }
                                div.card-body {
                                    @if !s(item, "heading").is_empty() {
                                        h3 {
                                            @if s(item, "link").is_empty() {
                                                (PreEscaped(s(item, "heading")))
                                            } @else {
                                                a.card-link href=(s(item, "link")) {
                                                    (PreEscaped(s(item, "heading")))
                                                }
                                            }
                                        }
                                    }
                                    @if !s(item, "text").is_empty() {
                                        div.text { (PreEscaped(s(item, "text"))) }
                                    }
                                    @if !s(item, "meta").is_empty() {
                                        p.meta { (s(item, "meta")) }
                                    }
                                }
                            }
                        }
                    }
                }
                (buttons(section.list("buttons"), "btn", "link"))
            }
        }
    }
}

/// One sentence, large.
fn quote(section: &Section) -> Markup {
    html! {
        @if !section.text("text").is_empty() {
            section class=(band("quote", section)) {
                figure.wrap {
                    blockquote { (PreEscaped(section.text("text"))) }
                    @if !section.text("author").is_empty() {
                        figcaption { (section.text("author")) }
                    }
                }
            }
        }
    }
}

/// Pictures in a grid, or in a row that scrolls sideways.
fn gallery(ctx: &Context, section: &Section, state: &mut PageState) -> Markup {
    let images: Vec<&Value> = section
        .list("images")
        .iter()
        .filter(|image| !s(image, "src").is_empty())
        .collect();
    let columns = match section.text("columns") {
        "2" => "cols-2",
        "4" => "cols-4",
        _ => "cols-3",
    };
    let figure = |image: &Value, state: &mut PageState| {
        html! {
            (img(state, s(image, "src"), s(image, "alt"), "", ""))
            @if !s(image, "caption").is_empty() {
                figcaption { (s(image, "caption")) }
            }
        }
    };
    html! {
        section class=(band("gallery", section)) {
            div.wrap {
                @if !section.text("heading").is_empty() {
                    (heading(state, "center", section.text("heading")))
                }
                @if section.text("layout") == "carousel" {
                    div.carousel.gallery-row aria-roledescription="carousel" {
                        div.carousel-track tabindex="0" {
                            @for image in &images {
                                figure.carousel-item { (figure(image, state)) }
                            }
                        }
                        (carousel_buttons(ctx, images.len()))
                    }
                } @else if !images.is_empty() {
                    ul class=(format!("gallery-grid {columns}")) {
                        @for image in &images {
                            li { figure { (figure(image, state)) } }
                        }
                    }
                }
            }
        }
    }
}

/// How to get in touch: a few words, a button, and the addresses.
fn contact(section: &Section, state: &mut PageState) -> Markup {
    let items = section.list("items");
    html! {
        section class=(band("contact", section)) {
            div.wrap {
                @if !section.text("heading").is_empty() {
                    (heading(state, "", section.text("heading")))
                }
                @if !section.text("text").is_empty() {
                    div.lede { (PreEscaped(section.text("text"))) }
                }
                (buttons(section.list("buttons"), "btn", "link"))
                @if !items.is_empty() {
                    ul.contact-list {
                        @for item in items {
                            li {
                                @if !s(item, "label").is_empty() {
                                    span.contact-label { (s(item, "label")) }
                                }
                                @if s(item, "link").is_empty() {
                                    span.contact-value { (s(item, "value")) }
                                } @else {
                                    a.contact-value href=(s(item, "link")) { (s(item, "value")) }
                                    @if !s(item, "action").is_empty() {
                                        a.contact-action href=(s(item, "link")) { (s(item, "action")) }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A row of links to other places: media, profiles, shops.
fn links(section: &Section) -> Markup {
    let items = section.list("links");
    let title = section.text("heading");
    html! {
        @if !items.is_empty() {
            nav class=(band("links", section)) aria-label=[some(title)] {
                div.wrap {
                    @if !title.is_empty() {
                        p.links-title { (title) }
                    }
                    ul {
                        @for item in items {
                            @let popup = b(item, "openAsPopup");
                            li {
                                a href=(s(item, "link")) target=[popup.then_some("_blank")]
                                    rel=[popup.then_some("noopener")] {
                                    @if !s(item, "icon").is_empty() {
                                        img.ico src=(s(item, "icon")) alt="" loading="lazy" decoding="async";
                                    }
                                    span { (s(item, "label")) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A heading, a line of text and a button, centred.
fn cta(section: &Section, state: &mut PageState) -> Markup {
    html! {
        section class=(band("cta", section)) {
            div.wrap {
                @if !section.text("heading").is_empty() {
                    (heading(state, "", section.text("heading")))
                }
                @if !section.text("text").is_empty() {
                    div.text { (PreEscaped(section.text("text"))) }
                }
                (buttons(section.list("buttons"), "btn", "link"))
            }
        }
    }
}

/// The readable text of a section, used when a page has no description of its
/// own.
pub fn section_text(section: &Section) -> String {
    let mut parts: Vec<String> = Vec::new();
    for key in [
        "heading",
        "text",
        "leftHeading",
        "leftText",
        "rightHeading",
        "rightText",
    ] {
        let text = plain_text(section.text(key));
        if !text.is_empty() {
            parts.push(text);
        }
    }
    for item in section.list("boxes").iter().chain(section.list("cards")) {
        for key in ["heading", "text"] {
            let text = plain_text(s(item, key));
            if !text.is_empty() {
                parts.push(text);
            }
        }
    }
    parts
        .join(". ")
        .replace(".. ", ". ")
        .replace("!. ", "! ")
        .replace("?. ", "? ")
}

/// Images in a section that have no alternative text, by their address.
/// Decorative images (flies, the hidden copy of reference logos) do not count.
pub fn images_without_alt(section: &Section) -> Vec<String> {
    let mut missing = Vec::new();
    match section.kind.as_str() {
        "References" => {
            for image in section.list("images") {
                if s(image, "altText").trim().is_empty() && !s(image, "imageUrl").is_empty() {
                    missing.push(s(image, "imageUrl").to_string());
                }
            }
        }
        "Image" if section.text("alt").trim().is_empty() && !section.text("src").is_empty() => {
            missing.push(section.text("src").to_string());
        }
        "Split" if section.text("alt").trim().is_empty() && !section.text("image").is_empty() => {
            missing.push(section.text("image").to_string());
        }
        "Gallery" => {
            for image in section.list("images") {
                if s(image, "alt").trim().is_empty() && !s(image, "src").is_empty() {
                    missing.push(s(image, "src").to_string());
                }
            }
        }
        _ => {}
    }
    missing
}
