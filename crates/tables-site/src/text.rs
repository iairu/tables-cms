//! Small text helpers: plain text out of HTML, shortening, dates.

/// Tags that sit inside a run of text; dropping them must not split a word
/// or push punctuation away from it.
const INLINE_TAGS: &[&str] = &[
    "a", "abbr", "b", "code", "em", "i", "mark", "s", "small", "span", "strong", "sub", "sup", "u",
];

/// The readable text of an HTML fragment: tags dropped, the common entities
/// decoded, runs of white space collapsed.
pub fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut tag: Option<String> = None;
    for ch in html.chars() {
        match (&mut tag, ch) {
            (None, '<') => tag = Some(String::new()),
            (None, _) => out.push(ch),
            (Some(name), '>') => {
                let name = name.trim_start_matches('/');
                let name = name
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .next()
                    .unwrap_or("");
                if !INLINE_TAGS.contains(&name.to_ascii_lowercase().as_str()) {
                    out.push(' ');
                }
                tag = None;
            }
            (Some(name), _) => name.push(ch),
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Shortens text to at most `max` characters, cutting at a word boundary and
/// ending with an ellipsis when something was cut.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    let cut = match cut.rfind(' ') {
        Some(space) if space > max / 2 => &cut[..space],
        _ => cut.as_str(),
    };
    format!("{}…", cut.trim_end_matches([' ', ',', ';', ':', '.', '-']))
}

/// The calendar date (year, month, day) of a time in milliseconds since the
/// Unix epoch, in UTC.
pub fn civil_date(millis: u64) -> (i64, u32, u32) {
    // Howard Hinnant's days-to-civil algorithm.
    let days = (millis / 86_400_000) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// A time as an ISO 8601 date: `2026-03-29`.
pub fn iso_date(millis: u64) -> String {
    let (year, month, day) = civil_date(millis);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_strips_markup() {
        assert_eq!(
            plain_text("<p>Hello <b>world</b></p><p>Again&nbsp;&amp; again</p>"),
            "Hello world Again & again"
        );
        assert_eq!(
            plain_text("<p>Hello <strong>world</strong>.</p><p>Next</p>"),
            "Hello world. Next"
        );
        assert_eq!(plain_text("one<br/>two<BR>three"), "one two three");
        assert_eq!(plain_text("no tags"), "no tags");
        assert_eq!(plain_text(""), "");
    }

    #[test]
    fn truncate_cuts_at_words() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("one two three four five", 14), "one two three…");
        assert_eq!(truncate("abcdefghijklmnop", 8), "abcdefg…");
        assert!(truncate("ľščťžýáíé ľščťžýáíé", 12).chars().count() <= 12);
    }

    #[test]
    fn dates() {
        assert_eq!(iso_date(0), "1970-01-01");
        assert_eq!(iso_date(1_700_000_000_000), "2023-11-14");
        assert_eq!(iso_date(951_782_400_000), "2000-02-29");
        assert_eq!(civil_date(1_796_500_000_000).0, 2026);
    }
}
