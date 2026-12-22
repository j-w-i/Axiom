//! The limits this host keeps, as they are told to a person: each from what it is kept by.

use std::time::Duration;

use axiom_journal::FRAMES;
use axiom_proto::{Limit, Unit, limits as wire};
use axiom_tools::copy;

use crate::{
    agents, attachments, connections, delegated, import, peers, questions, quota, schedules,
    server, transcripts,
};

/// Of an installed program that is an agent.
pub fn program() -> axiom_harness::Limits {
    axiom_harness::Limits::default()
}

/// Of the client for short texts (decision 0023): one request, one answer. Bytes of a diff that is
/// sent for a commit message (W-43).
pub const TEXT_DIFF: usize = 64 * 1024;
/// Subjects of the last commits that are sent with it, and bytes of each.
pub const TEXT_SUBJECTS: usize = 10;
pub const TEXT_SUBJECT: usize = 200;
/// Tokens the model may answer with, and bytes of its answer that are kept.
pub const TEXT_OUTPUT: u32 = 1024;
pub const TEXT_ANSWER: usize = 8 * 1024;
/// From the request to the end of its answer.
pub const TEXT_TIME: Duration = Duration::from_secs(60);

/// Of a copy of a folder.
pub fn copied() -> copy::Most {
    copy::Most::default()
}

pub fn kept() -> Vec<Limit> {
    let (program, copied) = (program(), copied());
    let n = |of: &str, what: &str, most: usize| one(of, what, most as u64, Unit::Count);
    let bytes = |of: &str, what: &str, most: u64| one(of, what, most, Unit::Bytes);
    let time = |of: &str, what: &str, most: Duration| one(of, what, most.as_secs(), Unit::Seconds);
    let none = |l: Limit, there: bool| Limit { most: l.most.filter(|_| there), ..l };
    let (p, a, s, f, h, t, c, e) = (
        "An installed program's agent",
        "Agents together",
        "What is said and kept",
        "Files",
        "The host",
        "Short texts",
        "Schedules",
        "Earlier conversations brought in",
    );
    vec![
        none(
            time(
                p,
                "Silence while it works, before it is stopped",
                program.silence.unwrap_or_default(),
            ),
            program.silence.is_some(),
        ),
        time(
            p,
            "It waits for an answer to a question, before it goes on without",
            questions::PATIENCE,
        ),
        n(p, "Questions of one agent that are open", axiom_proto::questions::OPEN),
        time(p, "Nothing to do before its program is ended", delegated::IDLE),
        one(p, "The last messages with it that are kept", FRAMES, Unit::Count),
        n(a, "Agents in a session", agents::MOST),
        n(a, "Agents that give each other work, one below another", peers::DEEPEST),
        n(a, "Runs an agent has begun and not heard the end of", peers::OWED),
        one(
            a,
            "Runs in a row that others may begin, without your word",
            u64::from(server::WAKES),
            Unit::Count,
        ),
        n(a, "Runs at once, in all sessions", server::RUNS),
        n(s, "Pinned sessions", axiom_proto::MOST_PINNED),
        n(s, "Messages that wait for an agent at work", agents::INBOX),
        bytes(s, "One message to an agent", wire::TEXT as u64),
        bytes(s, "One message from an agent to another", peers::TEXT as u64),
        bytes(s, "One part of an answer", wire::TEXT as u64),
        bytes(s, "What a tool is given, and what it gives", wire::VALUE as u64),
        bytes(s, "What a request is about", wire::LONG as u64),
        n(s, "Files with one message", axiom_proto::MOST_ATTACHED),
        bytes(s, "All files with one message", attachments::MESSAGE),
        bytes(s, "A picture with a message", attachments::PICTURE),
        one(s, "Pixels of a picture with a message", attachments::PIXELS, Unit::Count),
        bytes(s, "Another file with a message", attachments::FILE),
        bytes(s, "All files that were given with messages", attachments::ALL),
        n(f, "Files in an agent's copy of a folder", copied.files),
        bytes(f, "An agent's copy of a folder", copied.bytes),
        bytes(f, "A file that is applied from a copy", copy::LARGEST),
        n(h, "Windows and terminals connected", server::CLIENTS),
        n(h, "Accounts and servers", connections::MOST),
        n(h, "Accounts whose plan's limits are kept", quota::ACCOUNTS),
        n(h, "Windows of a plan that are kept", quota::WINDOWS),
        bytes(t, "The diff a commit message is written from", TEXT_DIFF as u64),
        n(t, "Subjects of the last commits sent with it", TEXT_SUBJECTS),
        one(t, "Tokens the model may answer with", u64::from(TEXT_OUTPUT), Unit::Count),
        bytes(t, "The answer that is kept", TEXT_ANSWER as u64),
        time(t, "How long it may take to answer", TEXT_TIME),
        n(c, "Schedules", schedules::MOST),
        n(c, "The last starts of one that are kept", schedules::PAST),
        time(c, "How late one is still started after the host was away", schedules::LATE),
        n(e, "A program's files that are looked through for a list", transcripts::FILES),
        time(e, "How long that may take", transcripts::LOOKING),
        n(e, "Conversations brought in at once", import::AT_ONCE),
        bytes(e, "Read of one conversation's file", transcripts::FILE),
        n(e, "Messages kept of one, beside the first", transcripts::MESSAGES),
        bytes(e, "Text kept of one", transcripts::TEXT as u64),
    ]
}

fn one(of: &str, what: &str, most: u64, unit: Unit) -> Limit {
    Limit { of: of.into(), what: what.into(), most: Some(most), unit }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Those that no test keeps by trying are at least told from what they are kept by.
    #[test]
    fn each_is_of_what_it_says() {
        let all = kept();
        for (what, most) in [
            ("Silence", program().silence.map_or(0, |s| s.as_secs())),
            ("Nothing to do", delegated::IDLE.as_secs()),
            ("waits for an answer", questions::PATIENCE.as_secs()),
            ("Questions of one agent", axiom_proto::questions::OPEN as u64),
            ("last messages", FRAMES),
            ("one below another", peers::DEEPEST as u64),
            ("not heard the end of", peers::OWED as u64),
            ("in a row", u64::from(server::WAKES)),
            ("Runs at once", server::RUNS as u64),
            ("from an agent to another", peers::TEXT as u64),
            ("part of an answer", wire::TEXT as u64),
            ("a tool is given", wire::VALUE as u64),
            ("a request is about", wire::LONG as u64),
            ("Files in an agent's copy", copied().files as u64),
            ("An agent's copy of a folder", copied().bytes),
            ("applied from a copy", copy::LARGEST),
            ("commit message is written from", TEXT_DIFF as u64),
            ("Subjects of the last", TEXT_SUBJECTS as u64),
            ("Tokens the model", u64::from(TEXT_OUTPUT)),
            ("The answer that is kept", TEXT_ANSWER as u64),
            ("may take to answer", TEXT_TIME.as_secs()),
            ("Schedules", schedules::MOST as u64),
            ("last starts of one", schedules::PAST as u64),
            ("How late", schedules::LATE.as_secs()),
            ("looked through for a list", transcripts::FILES as u64),
            ("How long that may take", transcripts::LOOKING.as_secs()),
            ("brought in at once", import::AT_ONCE as u64),
            ("Read of one conversation's file", transcripts::FILE),
            ("Messages kept of one", transcripts::MESSAGES as u64),
            ("Text kept of one", transcripts::TEXT as u64),
        ] {
            let of: Vec<_> = all.iter().filter(|l| l.what.contains(what)).collect();
            assert_eq!(of.iter().map(|l| l.most).collect::<Vec<_>>(), [Some(most)], "{what}");
        }
    }
}
