//! What agents, scripts and the host write never reaches the terminal as control codes, and never
//! looks like what it is not (SI-15).

use std::fmt::Write;

use axiom_host::hidden::{hidden, joins};

/// Prose: many lines, as they are, with everything that does not print made visible. The marks
/// that make one emoji or one word of several characters stay where they do that.
pub fn block(s: &str) -> String {
    let mut before = '\n';
    escape(
        s,
        |c| {
            let kept = matches!(c, '\n' | '\t') || joins(before, c);
            before = c;
            kept
        },
        |o, c| o.extend(c.escape_unicode()),
    )
}

/// One line, whatever it holds: an approval cannot forge the line after it, or hide a part of
/// itself.
pub fn line(s: &str) -> String {
    escape(
        s,
        |_| false,
        |o, c| match c {
            '\n' | '\r' | '\t' => o.extend(c.escape_default()),
            c => o.extend(c.escape_unicode()),
        },
    )
}

/// JSON stays JSON. Its line breaks are the printer's: those in strings are escaped already.
pub fn json(s: &str) -> String {
    escape(
        s,
        |c| c == '\n',
        |o, c| {
            for u in c.encode_utf16(&mut [0; 2]) {
                let _ = write!(o, "\\u{u:04x}");
            }
        },
    )
}

fn escape(s: &str, mut keep: impl FnMut(char) -> bool, put: impl Fn(&mut String, char)) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let kept = keep(c);
        if hidden(c) && !kept { put(&mut out, c) } else { out.push(c) }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVIL: &str = "a\u{1b}]0;x\u{7}\u{9b}31m\u{7f}\u{202e}\u{200d}\u{2028}\u{e0041}é";

    #[test]
    fn nothing_hidden_is_left() {
        for f in [block, line, json] {
            assert!(!f(EVIL).chars().any(hidden), "{}", f(EVIL));
            assert!(f(EVIL).starts_with("a\\u"));
            assert!(f(EVIL).ends_with('é'));
        }
    }

    #[test]
    fn a_line_is_one_line_and_a_block_keeps_its_own() {
        assert_eq!(line("ls\r\n-- Completed\t"), "ls\\r\\n-- Completed\\t");
        assert_eq!(block("a\n\tb\r"), "a\n\tb\\u{d}");
    }

    #[test]
    fn an_approval_hides_nothing_at_all() {
        let all = (0..=0x10ffff).filter_map(char::from_u32);
        let bad: Vec<char> = all.filter(|c| hidden(*c)).collect();
        for c in &bad {
            let shown = line(&format!("ls{c}x"));
            assert!(
                shown.starts_with("ls\\") && shown.ends_with('x') && shown.is_ascii(),
                "{shown}"
            );
        }
        // The isolates and their neighbours, fillers, blanks, selectors, tags.
        for c in (0x2065..=0x206f).chain([
            0x34f, 0x115f, 0x1160, 0x17b4, 0x180e, 0x2800, 0x3164, 0xfe00, 0xfe0f, 0xffa0, 0xfff8,
            0x16fe4, 0x1d159, 0x1da9b, 0xe0001, 0xe007f, 0xe0100, 0xe01ef, 0xe0fff,
        ]) {
            assert!(bad.contains(&char::from_u32(c).unwrap()), "{c:x}");
        }
        // Nothing that is drawn.
        for c in
            " ~é\u{a1}\u{5d0}\u{627}\u{3042}\u{ac00}\u{2060e}\u{fffd}\u{1f600}\u{1d15a}".chars()
        {
            assert!(!hidden(c), "{:x}", c as u32);
        }
    }

    #[test]
    fn prose_keeps_the_marks_that_make_an_emoji_or_a_word() {
        for s in [
            "\u{1f469}\u{200d}\u{1f4bb} and \u{2764}\u{fe0f}\u{200d}\u{1f525}",
            "1\u{fe0f}\u{20e3}",
            "\u{645}\u{6cc}\u{200c}\u{62e}",
            "\u{915}\u{94d}\u{200d}",
        ] {
            assert_eq!(block(s), s);
            assert!(line(s).contains("\\u{"), "not in an approval");
        }
        // Where they make nothing, they hide something.
        assert_eq!(
            block("a\u{200d}b\u{fe0f}c\u{1f600}\u{fe00}"),
            "a\\u{200d}b\\u{fe0f}c\u{1f600}\\u{fe00}"
        );
    }

    #[test]
    fn json_is_still_json() {
        let v = serde_json::json!({ "t": EVIL, "n": "a\nb" });
        let text = json(&serde_json::to_string_pretty(&v).unwrap_or_default());
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).ok(), Some(v));
    }
}
