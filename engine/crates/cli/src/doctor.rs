//! How the host is, also if there is none that answers.

use std::io::{self, Write};

use axiom_host::paths::Paths;
use axiom_proto::{Call, Report};
use serde_json::json;

use crate::{
    Error, connect,
    plain::{block, line},
    print,
};

/// Lines of its log, where there is no host.
const LAST: usize = 20;
/// Something is wrong.
const WRONG: u8 = 2;

pub async fn run(compact: bool) -> Result<u8, Error> {
    let answer = match connect().await {
        Ok(mut c) => c.call(Call::HostReport {}).await?,
        Err(e) => return silent(&e, compact),
    };
    let r: Report = serde_json::from_value(answer.clone())?;
    if compact {
        print(&answer, true)?;
    } else {
        let mut out = io::stdout().lock();
        write!(out, "{}", block(&r.text))?;
        out.flush()?;
    }
    Ok(if r.wrong.is_empty() { 0 } else { WRONG })
}

/// What there is of a host that does not answer. Its lock is not tried: one that begins now would
/// find it taken.
fn silent(why: &Error, compact: bool) -> Result<u8, Error> {
    let paths = Paths::discover().ok_or("no data directory: set AXIOM_DATA")?;
    let of = [
        ("journal", paths.journal()),
        ("lock", paths.lock()),
        ("token", paths.token()),
        ("endpoint", paths.endpoint_file()),
    ];
    let there = of.map(|(name, p)| (name, p.exists()));
    if compact {
        let mut all = json!({"answers": false, "why": why.to_string()});
        for (name, is) in there {
            all[name] = is.into();
        }
        print(&all, true)?;
        return Ok(WRONG);
    }
    let mut out = io::stdout().lock();
    writeln!(out, "{}", block(&why.to_string()))?;
    for (name, is) in there {
        writeln!(out, "  its {name}: {}", if is { "there" } else { "not there" })?;
    }
    // Both are made when one begins, and go when it stops in order.
    let [_, _, token, endpoint] = there;
    let words = if token.1 || endpoint.1 {
        "One was here and did not stop in order, or is too busy to answer. The app starts another."
    } else {
        "None runs. The app starts one."
    };
    writeln!(out, "{words}")?;
    let last = std::fs::read_to_string(paths.log()).unwrap_or_default();
    let last: Vec<&str> = last.lines().rev().take(LAST).collect();
    if !last.is_empty() {
        writeln!(
            out,
            "The last it said (all of it is in {}):",
            line(&paths.log().display().to_string())
        )?;
    }
    for l in last.iter().rev() {
        writeln!(out, "  {}", line(l))?;
    }
    out.flush()?;
    Ok(WRONG)
}
