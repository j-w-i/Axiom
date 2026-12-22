//! How much of each account's plan is used, in words.

use std::io::{self, Write};

use axiom_host::until;
use axiom_proto::{AccountLimits, Connection, PlanWindow};

use crate::plain::line;

/// Older than this, a figure is said with its age.
const OLD: u64 = 10 * 60_000;

pub fn print(
    out: &mut impl Write,
    all: &[AccountLimits],
    named: &[Connection],
    now: u64,
) -> io::Result<()> {
    if all.iter().all(|a| a.windows.is_empty()) {
        return writeln!(
            out,
            "No program has said how much of its plan is used. They say it while they run."
        );
    }
    for (i, a) in all.iter().enumerate() {
        let account = match &a.connection {
            None => "its own sign-in".to_owned(),
            Some(id) => named.iter().find(|c| c.id == *id).map_or(id.clone(), |c| c.name.clone()),
        };
        let gap = if i > 0 { "\n" } else { "" };
        writeln!(out, "{gap}{}: {}", line(&a.harness), line(&account))?;
        for w in &a.windows {
            writeln!(out, "  {:<24}  {}", line(&w.name), one(w, now))?;
        }
    }
    Ok(())
}

fn one(w: &PlanWindow, now: u64) -> String {
    let passed = w.resets_at.filter(|at| *at <= now);
    let mut said = vec![match (w.reached, w.used, passed) {
        (true, ..) => "limit reached".to_owned(),
        // 99.6 % is not all of it.
        (_, Some(u), _) => format!("{:.0} % used", (u * 100.0).floor()),
        (_, None, Some(at)) => format!("not known since it reset {} ago", until(now, at)),
        _ => "not said".to_owned(),
    }];
    if let Some(at) = w.resets_at.filter(|at| *at > now) {
        said.push(format!("resets in {}", until(at, now)));
    }
    if passed.is_none() && w.at + OLD < now {
        said.push(format!("said {} ago", until(now, w.at)));
    }
    said.join(", ")
}

#[cfg(test)]
mod tests {
    use axiom_proto::{Provenance, WindowKind};

    use super::*;

    const HOUR: u64 = 3_600_000;
    const NOW: u64 = 1_795_600_000_000;

    #[test]
    fn each_account_with_its_windows() {
        let w = |name: &str, used, resets_at, at| PlanWindow {
            id: name.into(),
            name: name.into(),
            kind: WindowKind::Other,
            used,
            resets_at,
            minutes: None,
            reached: name == "full",
            provenance: Provenance::Reported,
            at,
        };
        let all = [
            AccountLimits {
                harness: "claude".into(),
                connection: None,
                windows: vec![
                    w("5 hours", Some(0.919), Some(NOW + 2 * HOUR), NOW - 1000),
                    w("week", None, Some(NOW - 3 * HOUR), NOW - 9 * HOUR),
                    w("full", Some(1.0), None, NOW - HOUR),
                    w("other", None, None, NOW),
                ],
            },
            AccountLimits {
                harness: "codex".into(),
                connection: Some("c_9\u{1b}".into()),
                windows: vec![w("a\nb", Some(0.0), None, NOW)],
            },
        ];
        let mut out = Vec::new();
        print(&mut out, &all, &[], NOW).unwrap();
        let want = "\
claude: its own sign-in
  5 hours                   91 % used, resets in 2 h
  week                      not known since it reset 3 h ago
  full                      limit reached, said 1 h ago
  other                     not said

codex: c_9\\u{1b}
  a\\nb                      0 % used
";
        assert_eq!(String::from_utf8(out).unwrap(), want);
        let mut out = Vec::new();
        print(&mut out, &[], &[], NOW).unwrap();
        assert!(String::from_utf8(out).unwrap().starts_with("No program has said"));
    }
}
