//! What an agent asks its person: which way to go, never whether it may. A question is no approval
//! and has nothing in common with one (SI-2): other types, other events, other calls. Nothing is
//! allowed by an answer, and nothing in one is ever taken for a yes.

use serde::{Deserialize, Serialize};

use crate::limits::text_len;

/// Asked at once, at most.
pub const ASKS: usize = 4;
/// Of each, what may be chosen from.
pub const OPTIONS: usize = 12;
/// Questions of one agent that are open.
pub const OPEN: usize = 3;
/// A question's text, and what a person says in their own words.
pub const TEXT: usize = 4 * 1024;
/// A question's name, and an option's.
pub const LABEL: usize = 200;
/// What more is said of an option.
pub const DETAIL: usize = 1024;
/// A name that tells a question or an option from the others. Harnesses make them.
const ID: usize = 200;

/// One thing that is asked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub id: String,
    /// A word or two for it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub head: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<AskOption>,
    /// Several may be chosen.
    #[serde(default, skip_serializing_if = "crate::not")]
    pub many: bool,
    /// It can be answered in own words.
    #[serde(default, skip_serializing_if = "crate::not")]
    pub own: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// What a person answered to one [`Ask`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    /// Which one.
    pub id: String,
    /// What was chosen, by the options' ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
}

/// What became of a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Closed {
    Answered,
    /// A person put it away.
    Dismissed,
    /// Who asked waits no longer.
    Expired,
    #[serde(other)]
    Unknown,
}

/// Why something cannot be asked, or answered so. In words for who did it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Odd {
    #[error("nothing is asked")]
    Nothing,
    #[error("{0} things are asked at once; {ASKS} may be")]
    TooMany(usize),
    #[error("the question {0} has {1} options; {OPTIONS} may be given")]
    Options(usize, usize),
    #[error("the question {0} has no text")]
    NoText(usize),
    #[error("an option of the question {0} has no label")]
    NoLabel(usize),
    #[error("the question {0} has neither options nor room for own words")]
    NoWay(usize),
    #[error("two of them cannot be told apart")]
    Twice,
    #[error("its {0} has {1} bytes; more than {2} cannot be shown whole")]
    TooLong(&'static str, usize, usize),
    #[error("not everything is answered")]
    Unanswered,
    #[error("there is no such option")]
    NoOption,
    #[error("only one can be chosen")]
    One,
    #[error("it is not to be answered in own words")]
    NoWords,
}

fn within(what: &'static str, s: &str, max: usize) -> Result<(), Odd> {
    let bytes = text_len(s);
    if bytes > max { Err(Odd::TooLong(what, bytes, max)) } else { Ok(()) }
}

fn differ<'a>(all: impl Iterator<Item = &'a str>) -> Result<(), Odd> {
    let mut seen = std::collections::BTreeSet::new();
    for s in all {
        if s.is_empty() || !seen.insert(s) {
            return Err(Odd::Twice);
        }
    }
    Ok(())
}

/// Whether it can be asked as it is. Nothing of it is ever cut (SI-15): a person cannot answer what
/// they are not shown.
pub fn check(asks: &[Ask]) -> Result<(), Odd> {
    if asks.is_empty() {
        return Err(Odd::Nothing);
    }
    if asks.len() > ASKS {
        return Err(Odd::TooMany(asks.len()));
    }
    differ(asks.iter().map(|a| a.id.as_str()))?;
    for (n, a) in (1..).zip(asks) {
        if a.text.trim().is_empty() {
            return Err(Odd::NoText(n));
        }
        if a.options.len() > OPTIONS {
            return Err(Odd::Options(n, a.options.len()));
        }
        if a.options.is_empty() && !a.own {
            return Err(Odd::NoWay(n));
        }
        within("id", &a.id, ID)?;
        within("head", &a.head, LABEL)?;
        within("text", &a.text, TEXT)?;
        differ(a.options.iter().map(|o| o.id.as_str()))?;
        for o in &a.options {
            if o.label.trim().is_empty() {
                return Err(Odd::NoLabel(n));
            }
            within("option's id", &o.id, ID)?;
            within("label", &o.label, LABEL)?;
            within("detail", &o.detail, DETAIL)?;
        }
    }
    Ok(())
}

/// Whether `picks` answers all of `asks`, and nothing else. In the order they were asked.
pub fn answers(asks: &[Ask], picks: Vec<Pick>) -> Result<Vec<Pick>, Odd> {
    if picks.len() != asks.len() {
        return Err(Odd::Unanswered);
    }
    let mut out = Vec::new();
    for a in asks {
        let p = picks.iter().find(|p| p.id == a.id).ok_or(Odd::Unanswered)?;
        let words = p.words.as_deref().map(str::trim).filter(|w| !w.is_empty());
        if words.is_some() && !a.own {
            return Err(Odd::NoWords);
        }
        within("answer", words.unwrap_or_default(), TEXT)?;
        differ(p.options.iter().map(String::as_str))?;
        if !p.options.iter().all(|o| a.options.iter().any(|x| x.id == *o)) {
            return Err(Odd::NoOption);
        }
        match p.options.len() + usize::from(words.is_some()) {
            0 => return Err(Odd::Unanswered),
            n if n > 1 && !a.many => return Err(Odd::One),
            _ => {}
        }
        let mut options = p.options.clone();
        // As they were shown, not as they were clicked.
        options.sort_by_key(|o| a.options.iter().position(|x| x.id == *o));
        out.push(Pick { id: a.id.clone(), options, words: words.map(str::to_owned) });
    }
    Ok(out)
}

/// What was chosen of `a`, by its labels, and the own words last.
pub fn labels(a: &Ask, p: &Pick) -> Vec<String> {
    let label = |id: &String| a.options.iter().find(|o| o.id == *id).map(|o| o.label.clone());
    p.options.iter().filter_map(label).chain(p.words.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(options: usize, many: bool, own: bool) -> Ask {
        let option = |n: usize| AskOption {
            id: n.to_string(),
            label: format!("L{n}"),
            detail: String::new(),
        };
        Ask {
            id: "a".into(),
            head: "H".into(),
            text: "T?".into(),
            options: (1..=options).map(option).collect(),
            many,
            own,
        }
    }
    fn pick(options: &[&str], words: Option<&str>) -> Vec<Pick> {
        let options = options.iter().map(|o| (*o).to_owned()).collect();
        vec![Pick { id: "a".into(), options, words: words.map(str::to_owned) }]
    }

    #[test]
    fn what_cannot_be_asked_is_said_and_not_cut() {
        assert_eq!(check(&[ask(2, false, false)]), Ok(()));
        assert_eq!(check(&[ask(0, false, true)]), Ok(()));
        assert_eq!(check(&[]), Err(Odd::Nothing));
        let mut five: Vec<Ask> = (0..5).map(|_| ask(2, false, false)).collect();
        for (n, a) in five.iter_mut().enumerate() {
            a.id = n.to_string();
        }
        assert_eq!(check(&five), Err(Odd::TooMany(5)));
        assert_eq!(check(&five[..4]), Ok(()));
        assert_eq!(check(&[ask(13, false, false)]), Err(Odd::Options(1, 13)));
        assert_eq!(check(&[ask(12, false, false)]), Ok(()));
        assert_eq!(check(&[ask(0, false, false)]), Err(Odd::NoWay(1)));
        assert_eq!(check(&[ask(1, false, false), ask(1, false, false)]), Err(Odd::Twice));
        let mut a = ask(2, false, false);
        a.options[1].id = "1".into();
        assert_eq!(check(&[a]), Err(Odd::Twice));
        // Each at its limit, and one more.
        type Of = fn(&mut Ask) -> &mut String;
        let all: [(&str, usize, Of); 4] = [
            ("text", TEXT, |a| &mut a.text),
            ("head", LABEL, |a| &mut a.head),
            ("label", LABEL, |a| &mut a.options[0].label),
            ("detail", DETAIL, |a| &mut a.options[0].detail),
        ];
        for (what, max, of) in all {
            let mut a = ask(2, false, false);
            *of(&mut a) = "x".repeat(max);
            assert_eq!(check(std::slice::from_ref(&a)), Ok(()), "{what}");
            of(&mut a).push('x');
            assert_eq!(check(&[a]), Err(Odd::TooLong(what, max + 1, max)));
        }
    }

    #[test]
    fn an_answer_is_of_what_was_asked() {
        let (one, many) = (vec![ask(3, false, true)], vec![ask(3, true, true)]);
        assert_eq!(answers(&one, pick(&["2"], None)), Ok(pick(&["2"], None)));
        assert_eq!(answers(&one, pick(&[], Some(" mine "))), Ok(pick(&[], Some("mine"))));
        assert_eq!(answers(&one, pick(&["2"], Some("mine"))), Err(Odd::One));
        assert_eq!(answers(&one, pick(&["1", "2"], None)), Err(Odd::One));
        assert_eq!(answers(&one, pick(&["9"], None)), Err(Odd::NoOption));
        assert_eq!(answers(&one, pick(&[], Some("  "))), Err(Odd::Unanswered));
        assert_eq!(answers(&one, vec![]), Err(Odd::Unanswered));
        assert_eq!(answers(&many, pick(&["3", "1"], Some("x"))), Ok(pick(&["1", "3"], Some("x"))));
        assert_eq!(answers(&many, pick(&["1", "1"], None)), Err(Odd::Twice));
        assert_eq!(answers(&[ask(2, true, false)], pick(&["1"], Some("x"))), Err(Odd::NoWords));
        let long = "x".repeat(TEXT + 1);
        assert!(matches!(answers(&one, pick(&[], Some(&long))), Err(Odd::TooLong(..))));
        assert_eq!(labels(&many[0], &pick(&["1", "3"], Some("x"))[0]), ["L1", "L3", "x"]);
    }
}
