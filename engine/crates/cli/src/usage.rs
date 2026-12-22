//! What was used and what it cost, in words.

use std::io::{self, Write};

use axiom_host::usage::{day, days_before};
use axiom_proto::{Call, Connection, Lane, Provenance, UsageBy, UsageCost, UsageRow, UsageSum};

use crate::plain::line;

/// How far back is looked if nobody says: this day and those before it.
const DAYS: i64 = 30;

/// The question, or none if it is not one.
pub fn call(args: &[&str], now: u64) -> Option<Call> {
    let (mut from, mut by) = (days_before(now, DAYS - 1)?, UsageBy::Day);
    for a in args.chunks(2) {
        match *a {
            ["--since", d] => from = day(d)?,
            ["--by", "day"] => by = UsageBy::Day,
            ["--by", "model"] => by = UsageBy::Model,
            ["--by", "account"] => by = UsageBy::Account,
            ["--by", "session"] => by = UsageBy::Session,
            _ => return None,
        }
    }
    // What is used while it is asked is in it.
    Some(Call::UsageSum { from, to: now.saturating_add(60_000), by, offset_minutes: None })
}

pub fn print(
    out: &mut impl Write,
    s: &UsageSum,
    by: UsageBy,
    named: &[Connection],
) -> io::Result<()> {
    if s.rows.is_empty() {
        return writeln!(out, "Nothing was used in that time.");
    }
    let (first, wide) = match by {
        UsageBy::Day => ("day", 12),
        UsageBy::Model => ("model", 32),
        UsageBy::Account => ("account", 32),
        UsageBy::Session => ("session", 32),
    };
    writeln!(
        out,
        "{first:<wide$}  {:>8}  {:>8}  {:>8}  {:>8}  {:<20}  the API would have charged",
        "read", "cached", "to cache", "written", "paid"
    )?;
    for r in &s.rows {
        one(out, &name(r, by, named), wide, r)?;
    }
    if s.more > 0 {
        writeln!(out, "and {} more", s.more)?;
    }
    one(out, "all", wide, &s.all)?;
    let a = &s.all;
    if a.untold > 0 {
        writeln!(out, "\nNobody said how much {} of {} runs used.", a.untold, a.runs)?;
    }
    if a.unpriced > 0 {
        let gap = if a.untold > 0 { "" } else { "\n" };
        writeln!(out, "{gap}Nobody said what {} of {} runs cost.", a.unpriced, a.runs)?;
    }
    Ok(())
}

fn name(r: &UsageRow, by: UsageBy, named: &[Connection]) -> String {
    let key = r.key.as_deref();
    match by {
        UsageBy::Day | UsageBy::Model => key.unwrap_or("not said").to_owned(),
        UsageBy::Session => r.name.as_deref().or(key).unwrap_or("removed sessions").to_owned(),
        UsageBy::Account => {
            let harness = r.harness.as_deref().unwrap_or("not said");
            match key {
                None => harness.to_owned(),
                Some(k) => {
                    let name = named.iter().find(|c| c.id == k).map_or(k, |c| c.name.as_str());
                    format!("{name} ({harness})")
                }
            }
        }
    }
}

fn one(out: &mut impl Write, name: &str, wide: usize, r: &UsageRow) -> io::Result<()> {
    let mut name = line(name);
    if name.chars().count() > wide {
        name = name.chars().take(wide - 1).chain(['…']).collect();
    }
    let [read, cached, wrote, out_] =
        [r.input, r.cache_read, r.cache_write, r.output].map(|n| n.map_or("?".into(), short));
    let costs = |paid: bool| {
        let all: Vec<String> =
            r.costs.iter().filter(|c| (c.lane == Lane::Key) == paid).map(cost).collect();
        if all.is_empty() { "-".to_owned() } else { all.join(", ") }
    };
    writeln!(
        out,
        "{name:<wide$}  {read:>8}  {cached:>8}  {wrote:>8}  {out_:>8}  {:<20}  {}",
        costs(true),
        costs(false)
    )
}

fn cost(c: &UsageCost) -> String {
    let how = match c.provenance {
        Provenance::Reported => "",
        Provenance::Measured => " measured",
        Provenance::Estimated => " estimated",
        Provenance::Unknown => " unconfirmed",
    };
    // What is less than a cent is not nothing.
    let amount = match c.amount {
        a if a > 0.0 && a < 0.01 => "<0.01".to_owned(),
        a => format!("{a:.2}"),
    };
    format!("{amount} {}{how}", line(&c.currency))
}

fn short(n: u64) -> String {
    let of = |unit: u64| format!("{}.{}", n / unit, n % unit * 10 / unit);
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => of(1_000) + "k",
        1_000_000..1_000_000_000 => of(1_000_000) + "M",
        _ => of(1_000_000_000) + "G",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_said_is_not_nothing() {
        let c = |amount, currency: &str, lane, provenance| UsageCost {
            amount,
            currency: currency.into(),
            lane,
            provenance,
        };
        let row = UsageRow {
            key: Some("o\u{1b}pus".into()),
            input: Some(1_250),
            output: Some(0),
            costs: vec![
                c(1.5, "USD", Lane::Program, Provenance::Estimated),
                c(0.001, "USD", Lane::Key, Provenance::Reported),
            ],
            runs: 3,
            untold: 1,
            ..UsageRow::default()
        };
        let s = UsageSum { all: row.clone(), rows: vec![row], more: 0 };
        let mut out = Vec::new();
        print(&mut out, &s, UsageBy::Model, &[]).unwrap();
        let out = String::from_utf8(out).unwrap();
        let second = out.lines().nth(1).unwrap();
        assert!(second.starts_with("o\\u{1b}pus "), "{out}");
        let words: Vec<_> = second.split_whitespace().skip(1).collect();
        let want = ["1.2k", "?", "?", "0", "<0.01", "USD", "1.50", "USD", "estimated"];
        assert_eq!(words, want, "{out}");
        assert!(out.ends_with("\nNobody said how much 1 of 3 runs used.\n"), "{out}");
        assert!(call(&["--by", "model", "--since", "2026-12-01"], 1_797_940_800_000).is_some());
        assert!(call(&["--by"], 1_797_940_800_000).is_none());
        assert!(call(&["--since", "soon"], 1_797_940_800_000).is_none());
    }
}
