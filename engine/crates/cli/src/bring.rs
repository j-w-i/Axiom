//! `axiom bring`: earlier conversations of Claude Code and Codex (decision 0026). Without their
//! names it lists what there is of a folder; with them it brings those in.

use std::io::{self, Write};

use axiom_host::client::Client;
use axiom_proto::{Access, Brought, Call, Looked, Unit};
use serde_json::Value;

use crate::{Error, FAILED, USAGE, access, amount, line, print};

const PROGRAMS: [(&str, &str); 2] = [("claude", "Claude Code"), ("codex", "Codex")];

#[derive(Debug, PartialEq)]
pub struct Bring {
    folder: String,
    /// None: of both, for a list.
    program: Option<String>,
    account: Option<String>,
    /// None: only listed.
    chosen: Option<(Access, bool, Vec<String>)>,
}

/// `args`: after the command.
pub fn read(args: &[&str]) -> Result<Bring, Error> {
    let [folder, rest @ ..] = args else { return Err(USAGE.into()) };
    let (mut rest, mut account) = (rest.to_vec(), None);
    if let Some(i) = rest.iter().position(|a| *a == "--account") {
        let mut two = rest.drain(i..(i + 2).min(rest.len()));
        account = two.nth(1).map(str::to_owned);
        if account.is_none() {
            return Err(USAGE.into());
        }
    }
    let folder = std::fs::canonicalize(folder).map_err(|e| format!("{folder}: {e}"))?;
    let folder = folder.display().to_string();
    let (program, chosen) = match rest[..] {
        [] if account.is_none() => (None, None),
        [p] if known(p) => (Some(p.to_owned()), None),
        [p, a, ref more @ ..] if known(p) => {
            let ids: Vec<String> =
                more.iter().filter(|m| **m != "--trust").map(|m| (*m).to_owned()).collect();
            if ids.is_empty() || ids.iter().any(|i| i.starts_with('-')) {
                return Err(USAGE.into());
            }
            (Some(p.to_owned()), Some((access(a)?, more.contains(&"--trust"), ids)))
        }
        _ => return Err(USAGE.into()),
    };
    Ok(Bring { folder, program, account, chosen })
}

fn known(p: &str) -> bool {
    PROGRAMS.iter().any(|(id, _)| *id == p)
}

pub async fn run(c: &mut Client, b: Bring, compact: bool) -> Result<u8, Error> {
    let Bring { folder, program, account, chosen } = b;
    if let (Some(program), Some((access, trust, ids))) = (&program, chosen) {
        let program = program.clone();
        let call = Call::ImportBring { folder, program, account, ids, access, trust };
        let answer = c.call(call).await?;
        let all: Vec<Brought> = serde_json::from_value(answer.clone())?;
        if compact {
            print(&answer, true)?;
        } else {
            brought(&mut io::stdout().lock(), &all)?;
        }
        return Ok(if all.iter().all(|b| b.session.is_some()) { 0 } else { FAILED });
    }
    let mut every = serde_json::Map::new();
    for (id, name) in PROGRAMS {
        if program.as_deref().is_some_and(|p| p != id) {
            continue;
        }
        let call = Call::ImportLook {
            folder: folder.clone(),
            program: id.into(),
            account: account.clone(),
        };
        let answer = c.call(call).await?;
        if compact {
            every.insert(id.into(), answer);
        } else {
            looked(&mut io::stdout().lock(), name, &serde_json::from_value(answer)?)?;
        }
    }
    if compact { print(&Value::Object(every), true) } else { Ok(0) }
}

fn looked(out: &mut impl Write, name: &str, l: &Looked) -> io::Result<()> {
    if l.conversations.is_empty() {
        writeln!(out, "{name}: no conversations of this folder")?;
    } else {
        writeln!(out, "{name}: these can hold secrets you pasted")?;
    }
    for c in &l.conversations {
        let title = if c.title.is_empty() { "(without a title)" } else { &c.title };
        let here = c.session.as_ref().map_or(String::new(), |s| format!("  here as {}", s.0));
        let size = amount(Some(c.bytes), Unit::Bytes);
        writeln!(out, "  {}  {}  {size}  {}{}", line(&c.id), day(c.at), line(title), line(&here))?;
    }
    if !l.whole {
        writeln!(out, "  (not all of them were looked at)")?;
    }
    if l.packed > 0 {
        writeln!(out, "  ({} older ones of any folder are compressed and not read)", l.packed)?;
    }
    out.flush()
}

fn brought(out: &mut impl Write, all: &[Brought]) -> io::Result<()> {
    for b in all {
        let what = match (&b.session, &b.why) {
            (Some(s), _) if b.before => format!("was here already: {}", s.0),
            (Some(s), _) => format!("is here: {}", s.0),
            (None, why) => {
                format!("is not here: {}", why.as_deref().unwrap_or("it was not said why"))
            }
        };
        writeln!(out, "{}  {}", line(&b.id), line(&what))?;
    }
    out.flush()
}

/// The day of a time in milliseconds, in UTC.
fn day(ms: u64) -> String {
    // Years that begin in March, from the year 0.
    let days = ms / 86_400_000 + 719_468;
    let (era, d) = (days / 146_097, days % 146_097);
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let d = d - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let d = d - (153 * m + 2) / 5 + 1;
    let (m, next) = if m < 10 { (m + 3, 0) } else { (m - 9, 1) };
    format!("{:04}-{m:02}-{d:02}", era * 400 + y + next)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use axiom_proto::{Conversation, SessionId};

    use super::*;

    #[test]
    fn what_is_asked_for() {
        let read = |a: &[&str]| read(a).ok().map(|b| (b.program, b.account, b.chosen));
        let s = |s: &str| Some(s.to_owned());
        assert_eq!(read(&["/"]), Some((None, None, None)));
        assert_eq!(read(&["/", "codex"]), Some((s("codex"), None, None)));
        assert_eq!(read(&["/", "claude", "--account", "c_1"]), Some((s("claude"), s("c_1"), None)));
        let ids = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(
            read(&["/", "claude", "work", "--trust", "a", "b"]),
            Some((s("claude"), None, Some((Access::Work, true, ids))))
        );
        for bad in [
            &[][..],
            &["/", "goose"],
            &["/", "claude", "work"],
            &["/", "claude", "all", "a"],
            &["/", "claude", "work", "--all"],
            &["/", "claude", "--account"],
            &["/", "--account", "c_1"],
            &["/no/such/folder"],
        ] {
            assert_eq!(read(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn it_is_told_in_words() {
        let c = |id: &str, title: &str, here: bool| Conversation {
            id: id.into(),
            title: title.into(),
            at: 1_797_904_999_500,
            bytes: 2048,
            session: here.then(|| SessionId("s_b1".into())),
        };
        let l = Looked {
            conversations: vec![c("a", "Mend\u{1b}[2J", true), c("b", "", false)],
            whole: false,
            packed: 2,
        };
        let mut out = Vec::new();
        looked(&mut out, "Codex", &l).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "Codex: these can hold secrets you pasted\n  a  2026-12-22  2 KiB  Mend\\u{1b}[2J  here as s_b1\n  \
             b  2026-12-22  2 KiB  (without a title)\n  (not all of them were looked at)\n  \
             (2 older ones of any folder are compressed and not read)\n"
        );
        assert_eq!(
            (day(0).as_str(), day(1_709_251_199_123).as_str()),
            ("1970-01-01", "2024-02-29")
        );
    }
}
