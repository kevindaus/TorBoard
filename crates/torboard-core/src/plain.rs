//! How names and titles are shown. Records keep whatever their author wrote,
//! and the signature covers that. Only what people see is tidied here.

/// Marks that sit on the letter before them. Real writing needs two at most in
/// a row, and dozens would cover the lines around them.
const MAX_MARKS: usize = 2;

fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{483}'..='\u{489}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}'
        | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}')
}

/// Shows nothing, so that two different names would look the same.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
        | '\u{e0000}'..='\u{e0fff}')
}

/// Also shows nothing, but Persian, Indian scripts and emoji need these between
/// other characters.
fn is_joiner(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}')
}

/// One line without anything that hides or covers other text. Empty if nothing
/// is left to see.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut marks = 0;
    for c in text.chars().filter(|c| !is_invisible(*c)) {
        marks = if is_mark(c) { marks + 1 } else { 0 };
        // On its own, each of these has nothing to change.
        let alone = out.chars().next_back().is_none_or(|last| last.is_whitespace() || is_joiner(last));
        if marks > MAX_MARKS || alone && is_joiner(c) {
            continue;
        }
        out.push(c);
    }
    out.split_whitespace().map(|word| word.trim_end_matches('\u{200d}')).collect::<Vec<_>>().join(" ")
}

/// A nickname as shown beside the account's tag. Leaves out anything written
/// like a tag, which could pass one account off as another.
pub fn plain_name(name: &str) -> String {
    let mut name = plain(name);
    // What is left after leaving one out could form another.
    while let Some(tag) = find_tag(&name) {
        name = plain(&name.replacen(&tag, "", 1));
    }
    name
}

/// Four groups of four digits, with one character between them.
fn find_tag(name: &str) -> Option<String> {
    let chars: Vec<char> = name.chars().collect();
    let is_tag = |part: &&[char]| {
        part.iter().enumerate().all(|(n, c)| if n % 5 == 4 { !c.is_alphanumeric() } else { c.is_ascii_hexdigit() })
    };
    chars.windows(19).find(is_tag).map(|part| part.iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_names_stay_as_they_are() {
        for name in
            ["kevin", "Niño", "Nin\u{303}o", "Trần Văn Ế", "علی‌رضا", "👩‍🚀 Ana", "❤️", "क्षेत्र", "李雷", "dead-beef"]
        {
            assert_eq!(plain_name(name), name);
        }
    }

    #[test]
    fn a_name_cannot_hide_anything() {
        assert_eq!(plain("ke\u{200b}vin\u{2060}  \u{3164}"), "kevin");
        for nothing in ["\u{200b}", "\u{200d}\u{200d}", "\u{3164}\u{fe0f}", " \u{2800} "] {
            assert_eq!(plain(nothing), "", "{nothing:?}");
        }
        assert_eq!(plain(&format!("a{}b", "\u{301}".repeat(500))), "a\u{301}\u{301}b");
    }

    #[test]
    fn a_name_cannot_show_another_accounts_tag() {
        assert_eq!(plain_name("kevin 3ee2-a8a7-283c-b2fd"), "kevin");
        assert_eq!(plain_name("kevin (3EE2–a8a7–283c–b2fd)"), "kevin ()");
        assert_eq!(plain_name("3ee2 a8a7 283c 1111-2222-3333-4444 b2fd"), "-");
    }
}
