//! The few words the generated site itself says, per language.

/// A phrase of the site chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phrase {
    By,
    BackToBlog,
    NoBlogPosts,
    Blog,
    NotFound,
    NotFoundHint,
    Home,
    SkipToContent,
    Menu,
    Previous,
    Next,
    Draft,
}

/// The phrase in a language; English when the language has no translation.
pub fn t(phrase: Phrase, lang: &str) -> &'static str {
    use Phrase::*;
    let primary = lang.split(['-', '_']).next().unwrap_or(lang);
    match (primary, phrase) {
        ("sk", By) => "Autor",
        ("sk", BackToBlog) => "← Späť na blog",
        ("sk", NoBlogPosts) => "Zatiaľ žiadne príspevky.",
        ("sk", NotFound) => "Stránka sa nenašla",
        ("sk", NotFoundHint) => "Späť na úvodnú stránku",
        ("sk", Home) => "Domov",
        ("sk", SkipToContent) => "Preskočiť na obsah",
        ("sk", Previous) => "Predchádzajúce",
        ("sk", Next) => "Ďalšie",
        ("sk", Draft) => "Koncept",
        ("cs", By) => "Autor",
        ("cs", BackToBlog) => "← Zpět na blog",
        ("cs", NoBlogPosts) => "Zatím žádné příspěvky.",
        ("cs", NotFound) => "Stránka nenalezena",
        ("cs", NotFoundHint) => "Zpět na úvodní stránku",
        ("cs", Home) => "Domů",
        ("cs", SkipToContent) => "Přeskočit na obsah",
        ("cs", Previous) => "Předchozí",
        ("cs", Next) => "Další",
        ("cs", Draft) => "Koncept",
        ("de", By) => "Von",
        ("de", BackToBlog) => "← Zurück zum Blog",
        ("de", NoBlogPosts) => "Noch keine Beiträge.",
        ("de", NotFound) => "Seite nicht gefunden",
        ("de", NotFoundHint) => "Zur Startseite",
        ("de", Home) => "Startseite",
        ("de", SkipToContent) => "Zum Inhalt springen",
        ("de", Menu) => "Menü",
        ("de", Previous) => "Zurück",
        ("de", Next) => "Weiter",
        ("de", Draft) => "Entwurf",
        (_, By) => "By",
        (_, BackToBlog) => "← Back to blog",
        (_, NoBlogPosts) => "No blog posts yet.",
        (_, Blog) => "Blog",
        (_, NotFound) => "Page not found",
        (_, NotFoundHint) => "Back to the home page",
        (_, Home) => "Home",
        (_, SkipToContent) => "Skip to content",
        (_, Menu) => "Menu",
        (_, Previous) => "Previous",
        (_, Next) => "Next",
        (_, Draft) => "Draft",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_english() {
        assert_eq!(t(Phrase::Home, "sk"), "Domov");
        assert_eq!(t(Phrase::Home, "sk-SK"), "Domov");
        assert_eq!(t(Phrase::Home, "xx"), "Home");
        assert_eq!(t(Phrase::Blog, "sk"), "Blog");
    }
}
