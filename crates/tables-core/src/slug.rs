//! URL slugs.

/// Turns a title into a URL slug: lower case, spaces become hyphens, anything
/// that is not a letter, digit, underscore or hyphen is dropped, and hyphens
/// never repeat or sit at either end.
///
/// Letters with diacritics are folded to their plain form first ("Ľuba
/// Struková" gives "luba-strukova"), which the Svelte version did not do.
pub fn slugify(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.trim().chars().flat_map(char::to_lowercase) {
        let ch = fold(ch);
        if ch.is_whitespace() || ch == '-' {
            if !out.is_empty() && !out.ends_with('-') {
                out.push('-');
            }
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Maps a lower-case letter with a diacritic to its plain ASCII letter.
fn fold(ch: char) -> char {
    match ch {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'č' | 'ć' | 'ç' | 'ĉ' | 'ċ' => 'c',
        'ď' | 'đ' => 'd',
        'é' | 'è' | 'ê' | 'ë' | 'ě' | 'ē' | 'ę' | 'ė' => 'e',
        'ğ' | 'ĝ' | 'ġ' | 'ģ' => 'g',
        'í' | 'ì' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
        'ĺ' | 'ľ' | 'ł' | 'ļ' => 'l',
        'ń' | 'ň' | 'ñ' | 'ņ' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ő' | 'ø' | 'ō' => 'o',
        'ŕ' | 'ř' | 'ŗ' => 'r',
        'ś' | 'š' | 'ş' | 'ŝ' | 'ș' => 's',
        'ť' | 'ţ' | 'ț' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' | 'ū' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ž' | 'ż' => 'z',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::slugify;

    #[test]
    fn plain_titles() {
        assert_eq!(slugify("New Page"), "new-page");
        assert_eq!(slugify("  About   us  "), "about-us");
        assert_eq!(slugify("Hello, World!"), "hello-world");
    }

    #[test]
    fn hyphens_collapse_and_trim() {
        assert_eq!(slugify("--a -- b--"), "a-b");
        assert_eq!(slugify("a - b"), "a-b");
        assert_eq!(slugify("!!!"), "");
        assert_eq!(slugify(""), "");
    }

    #[test]
    fn diacritics_fold() {
        assert_eq!(slugify("Ľuba Struková"), "luba-strukova");
        assert_eq!(slugify("Čo je nové?"), "co-je-nove");
        assert_eq!(slugify("ŽLTÝ kôň"), "zlty-kon");
    }

    #[test]
    fn underscores_and_digits_stay() {
        assert_eq!(slugify("Top 10_list"), "top-10_list");
    }
}
