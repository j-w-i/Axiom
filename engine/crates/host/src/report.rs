//! How the host is, in words its person can read before they give them to anybody. Nothing of what
//! was said, no name, no title and no folder is in it, and nothing is sent anywhere.

use std::{fmt::Write as _, path::Path, sync::Arc};

use axiom_proto::{Fault, JournalStand, Report, Runner, WireError, limits};

use crate::{agents, log, server::State};

/// Most sessions with a fault in one report; how many more there are is said.
const FAULTS: usize = 50;
/// Of one line that is not the host's own.
const LINE: usize = 300;

pub async fn report(st: &Arc<State>) -> Result<Report, WireError> {
    let internal = |e: &dyn std::fmt::Display| agents::bad(e.to_string());
    let (sessions, schema) = st.store.stand().await.map_err(|e| internal(&e))?;
    let written = st.agents.written(&st.store).await?;
    let (a, paths) = (st.agents.clone(), st.cfg.paths.clone());
    let (harnesses, bytes) = tokio::task::spawn_blocking(move || {
        let file = paths.journal();
        let size = |end: &str| {
            let mut p = file.clone().into_os_string();
            p.push(end);
            std::fs::metadata(p).map_or(0, |m| m.len())
        };
        (a.harnesses(&written), ["", "-wal", "-shm"].into_iter().map(size).sum())
    })
    .await
    .map_err(|e| internal(&e))?;
    let harnesses =
        harnesses?.into_iter().map(|h| Runner { id: h.id, found: h.program.is_some() }).collect();
    let (up, clients, runs) = st.counts();
    let mut r = Report {
        version: env!("CARGO_PKG_VERSION").into(),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        up,
        clients,
        runs,
        journal: JournalStand { bytes, sessions, schema },
        harnesses,
        log: log::last(),
        ..Report::default()
    };
    let (faults, damaged) = st.wrong();
    finish(&mut r, faults, damaged, &places(st.cfg.home.as_deref(), &st.cfg.paths.data));
    Ok(r)
}

/// What stands in front of the name of a folder of its person's, longest first.
fn places(home: Option<&Path>, data: &Path) -> Vec<String> {
    let mut all = Vec::new();
    for p in [Some(data), home].into_iter().flatten() {
        let real = std::fs::canonicalize(p).ok();
        for p in [Some(p), real.as_deref()].into_iter().flatten() {
            // A root would be everything.
            if p.parent().is_some() {
                all.push(p.display().to_string());
            }
        }
    }
    all.sort_by_key(|p| std::cmp::Reverse(p.len()));
    all.dedup();
    all
}

/// A line without what follows a place of its person's: where a path ends cannot be told, and what
/// is lost of a line is less than what it could give away.
fn clean(words: &str, places: &[String]) -> String {
    let at = places.iter().filter_map(|p| words.find(p.as_str())).min();
    let mut s = match at {
        Some(at) => format!("{}[a path is left out]", &words[..at]),
        None => words.to_owned(),
    };
    s = s.chars().map(|c| if crate::hidden::hidden(c) { ' ' } else { c }).collect();
    limits::clip(&mut s, LINE);
    s
}

fn finish(r: &mut Report, faults: Vec<Fault>, damaged: Option<String>, places: &[String]) {
    if let Some(d) = damaged {
        r.wrong.push(format!(
            "The journal is damaged: {}. What can be read of it is shown. Keep a copy of its file, \
             journal.db in the data folder, before anything else.",
            clean(&d, places)
        ));
    }
    if !faults.is_empty() {
        let n = faults.len();
        r.wrong.push(format!(
            "{} cannot be read or written. The others go on. Is the drive full, or does another \
             program hold the journal?",
            if n == 1 { "1 session".into() } else { format!("{n} sessions") }
        ));
    }
    if !r.harnesses.iter().any(|h| h.found) {
        r.wrong.push(
            "No program that runs agents was found. Install one, and look again in Accounts."
                .into(),
        );
    }
    let more = faults.len().saturating_sub(FAULTS);
    let short = |f: Fault| Fault { words: clean(&f.words, places), ..f };
    r.faults = faults.into_iter().take(FAULTS).map(short).collect();
    for l in &mut r.log {
        l.words = clean(&l.words, places);
    }
    r.text = text(r, more);
}

fn text(r: &Report, more: usize) -> String {
    let mut s = String::new();
    // Writing to a string does not fail.
    let _ = writeln!(s, "Axiom {} on {}, up {} s", r.version, r.os, r.up);
    let _ = writeln!(s, "Windows and other clients: {}. Runs that are on: {}.", r.clients, r.runs);
    let j = &r.journal;
    let many = if j.sessions == 1 { "" } else { "s" };
    let _ = writeln!(
        s,
        "Journal: {} bytes, {} session{many}, schema {}",
        j.bytes, j.sessions, j.schema
    );
    let is = |found: bool| {
        let all: Vec<&str> =
            r.harnesses.iter().filter(|h| h.found == found).map(|h| h.id.as_str()).collect();
        if all.is_empty() { "none".to_owned() } else { all.join(", ") }
    };
    let _ = writeln!(s, "Programs that were found: {}. Not found: {}.", is(true), is(false));
    s.push('\n');
    if r.wrong.is_empty() {
        s.push_str("All is well.\n");
    }
    for w in &r.wrong {
        let _ = writeln!(s, "{w}");
    }
    for f in &r.faults {
        let _ = writeln!(s, "  {}: {}", f.session, f.words);
    }
    if more > 0 {
        let _ = writeln!(s, "  and {more} more");
    }
    s.push_str(if r.log.is_empty() { "\nIts log is empty.\n" } else { "\nIts log, last:\n" });
    for l in &r.log {
        let at = i64::try_from(l.at).ok().and_then(|t| jiff::Timestamp::from_millisecond(t).ok());
        let at = at.map_or_else(|| l.at.to_string(), |t| format!("{t:.0}"));
        let _ = writeln!(s, "  {at} {}", l.words);
    }
    s
}

#[cfg(test)]
mod tests {
    use axiom_proto::{Logged, SessionId};

    use super::*;

    #[test]
    fn a_path_of_its_person_is_in_no_line() {
        let all = places(Some(Path::new("/home/ada")), Path::new("/data/ax"));
        assert_eq!(clean("open /home/ada/my secret/x: no", &all), "open [a path is left out]");
        assert_eq!(clean("/data/ax/quota.json: \u{1b}[2J", &all), "[a path is left out]");
        assert_eq!(clean("the disk\nis \u{202e}full", &all), "the disk is  full");
        assert!(places(Some(Path::new("/")), Path::new("/")).is_empty());
    }

    #[test]
    fn it_says_what_is_wrong_and_is_short_with_everything_at_its_bound() {
        let mut r = Report {
            harnesses: vec![Runner { id: "pi".into(), found: true }],
            log: vec![Logged { at: 1, words: "x\"".repeat(400) }; log::KEPT],
            ..Report::default()
        };
        let mut well = r.clone();
        finish(&mut well, vec![], None, &[]);
        assert!(well.wrong.is_empty() && well.text.contains("All is well."), "{}", well.text);
        let one = |n: u32| Fault { session: SessionId(format!("s_{n}")), words: "\"".repeat(500) };
        finish(&mut r, (0..200).map(one).collect(), Some("bad page".into()), &[]);
        assert_eq!((r.wrong.len(), r.faults.len()), (2, FAULTS));
        assert!(r.text.contains("200 sessions cannot") && r.text.contains("and 150 more"));
        assert!(r.text.contains("1970-01-01T00:00:00Z"), "{}", &r.text[..600]);
        let all = serde_json::to_string(&r).unwrap().len();
        assert!(all < 256 * 1024, "{all}");
    }
}
