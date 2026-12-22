//! Words that are handed in for the box of a new session (`axiom open --prompt`). A person reads them
//! there and sends them, or does not: nothing begins here, and nothing is allowed.

use axiom_proto::{Filled, PROMPT, WireError};

use crate::{agents::bad, hidden};

/// As they are shown. What cannot be seen is taken out, and how much that was is said (T11).
pub fn filled(prompt: &str) -> Result<Filled, WireError> {
    if prompt.chars().take(PROMPT + 1).count() > PROMPT {
        return Err(bad(format!("a prompt is handed in with at most {PROMPT} characters")));
    }
    let (mut out, mut hidden, mut before) = (String::with_capacity(prompt.len()), 0, '\n');
    for c in prompt.replace("\r\n", "\n").chars() {
        let shown = matches!(c, '\n' | '\t') || !hidden::hidden(c) || hidden::joins(before, c);
        if shown {
            out.push(c)
        } else {
            hidden += 1
        }
        before = c;
    }
    let prompt = out.trim().to_owned();
    if prompt.is_empty() {
        return Err(bad("there are no words in what is handed in"));
    }
    Ok(Filled { prompt, hidden })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cannot_be_seen_is_taken_out_and_counted() {
        let f = |s: &str| filled(s).map(|f| (f.prompt, f.hidden)).ok();
        let is = |s: &str, n| Some((s.to_owned(), n));
        assert_eq!(f("\nFix it.\r\n\tNow\n"), is("Fix it.\n\tNow", 0));
        assert_eq!(f("a\u{202e}b\u{200b}c\u{1b}[31m\u{e0041}"), is("abc[31m", 4));
        assert_eq!(f("\u{1f469}\u{200d}\u{1f4bb}"), is("\u{1f469}\u{200d}\u{1f4bb}", 0));
        assert_eq!(f("  \n"), None);
        assert_eq!(f("\u{200b}\u{e0041}"), None);
        // Characters, and not bytes.
        assert_eq!(f(&"é".repeat(PROMPT)).map(|f| f.0.chars().count()), Some(PROMPT));
        assert_eq!(f(&"é".repeat(PROMPT + 1)), None);
    }
}
