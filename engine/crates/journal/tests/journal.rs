// A test's helpers fail the test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::slice::from_ref;

use axiom_journal::{Error, Journal, Reader};
use axiom_proto::*;
use proptest::prelude::*;

const ALL: usize = usize::MAX;

fn ev(seq: u64, body: Body) -> Event {
    Event { seq, at: seq, body }
}
fn started(seq: u64, i: &str) -> Event {
    ev(
        seq,
        Body::ItemStarted {
            item: ItemId(i.into()),
            run: RunId("r".into()),
            agent: AgentId("a".into()),
            kind: ItemKind::Prose,
            name: String::new(),
            args: None,
            args_cut: 0,
            key: None,
            with: Vec::new(),
        },
    )
}
fn delta(seq: u64, i: &str, t: &str) -> Event {
    ev(seq, Body::ItemDelta { item: ItemId(i.into()), text: t.into() })
}
fn run(seq: u64) -> Event {
    ev(seq, Body::RunStarted { run: RunId("r".into()), agent: AgentId("a".into()), why: None })
}

#[test]
fn what_is_written_is_read_back() {
    let mut j = Journal::in_memory().unwrap();
    let s = SessionId::new();
    let first = j.create(&s, "T", Some("/w"), 5).unwrap();
    let more = [run(2), started(3, "i"), delta(4, "i", "he"), delta(5, "i", "llo")];
    j.append(&s, &more).unwrap();
    let mut all = vec![first];
    all.extend(more);
    assert_eq!(j.read(&s, 0, ALL).unwrap(), all);
    assert_eq!(j.read(&s, 3, 1).unwrap(), all[3..4]);
    let i = j.session(&s).unwrap().unwrap();
    assert!(i.running);
    assert_eq!((i.last_seq, i.updated, i.workspace.as_deref()), (5, 5, Some("/w")));
}

#[test]
fn a_gap_or_a_repeat_is_refused_whole() {
    let mut j = Journal::in_memory().unwrap();
    let s = SessionId::new();
    j.create(&s, "T", None, 1).unwrap();
    for bad in [vec![run(3)], vec![run(1)], vec![run(2), run(2)], vec![run(2), run(4)]] {
        assert!(matches!(j.append(&s, &bad), Err(Error::Damaged(_))));
    }
    assert_eq!(j.session(&s).unwrap().unwrap().last_seq, 1);
    assert_eq!(j.read(&s, 0, ALL).unwrap().len(), 1);
}

#[test]
fn a_failed_append_in_a_group_undoes_only_itself() {
    let mut j = Journal::in_memory().unwrap();
    let (a, b) = (SessionId::new(), SessionId::new());
    j.create(&a, "A", None, 1).unwrap();
    j.create(&b, "B", None, 1).unwrap();
    let none = SessionId::new();
    let r = j
        .append_group(&[
            (&a, &[run(2)]),
            (&b, &[run(2), run(9)]),
            (&none, &[run(1)]),
            (&a, &[started(3, "i")]),
        ])
        .unwrap();
    assert_eq!(r.iter().map(Result::is_ok).collect::<Vec<_>>(), [true, false, false, true]);
    assert_eq!(j.session(&a).unwrap().unwrap().last_seq, 3);
    assert_eq!(j.session(&b).unwrap().unwrap().last_seq, 1);
    assert_eq!(j.read(&b, 0, ALL).unwrap().len(), 1);
    assert!(!j.session(&b).unwrap().unwrap().running, "what was opened is undone too");
    j.append(&b, &[run(2)]).unwrap();
}

#[test]
fn ending_an_item_folds_its_deltas() {
    let mut j = Journal::in_memory().unwrap();
    let s = SessionId::new();
    j.create(&s, "T", None, 1).unwrap();
    let end = ev(
        6,
        Body::ItemEnded {
            item: ItemId("i".into()),
            outcome: Outcome::Completed,
            text: "hello".into(),
            result: None,
            result_cut: 0,
        },
    );
    j.append(
        &s,
        &[started(2, "i"), delta(3, "i", "hel"), started(4, "k"), delta(5, "i", "lo"), end.clone()],
    )
    .unwrap();
    let seqs: Vec<_> = j.read(&s, 0, ALL).unwrap().iter().map(|e| e.seq).collect();
    assert_eq!(seqs, [1, 2, 4, 6], "order is kept; folded deltas leave holes a reader skips");
}

fn asks(seq: u64, q: &str) -> Event {
    ev(
        seq,
        Body::RequestOpened {
            request: RequestId(q.into()),
            agent: AgentId("a".into()),
            what: "w".into(),
            subject: "s".into(),
            scope: "c".into(),
            answerable: Answerable::Live,
            digest: String::new(),
            item: None,
            session: false,
        },
    )
}
fn state(seq: u64, a: &str, state: AgentState) -> Event {
    ev(seq, Body::AgentState { agent: AgentId(a.into()), state })
}
fn cut_short(i: &str, text: &str) -> Body {
    Body::ItemEnded {
        item: ItemId(i.into()),
        outcome: Outcome::Interrupted,
        text: text.into(),
        result: None,
        result_cut: 0,
    }
}

#[test]
fn recovery_ends_what_was_open_and_keeps_the_text() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let (s, done) = (SessionId::new(), SessionId::new());
    {
        let mut j = Journal::open(&p).unwrap();
        j.create(&s, "T", None, 1).unwrap();
        let ended = ev(
            9,
            Body::ItemEnded {
                item: ItemId("b".into()),
                outcome: Outcome::Completed,
                text: "b".into(),
                result: None,
                result_cut: 0,
            },
        );
        j.append(
            &s,
            &[
                run(2),
                state(3, "a", AgentState::Running),
                state(4, "paused", AgentState::Running),
                // Items end in the order in which they began, whatever their names are.
                started(5, "z"),
                delta(6, "z", "par"),
                started(7, "b"),
                started(8, "c"),
                ended,
                delta(10, "z", "tial"),
                delta(11, "c", "more"),
                asks(12, "q"),
                state(13, "paused", AgentState::Paused),
                state(14, "asks", AgentState::Asking),
            ],
        )
        .unwrap();
        j.create(&done, "D", None, 1).unwrap();
        // no ending: the host is killed here
    }
    let mut j = Journal::open(&p).unwrap();
    assert!(j.session(&s).unwrap().unwrap().running);
    let (n, failed) = j.recover(9).unwrap();
    assert_eq!((n, failed.len()), (1, 0));
    let tail: Vec<_> = j.read(&s, 14, ALL).unwrap().into_iter().map(|e| e.body).collect();
    let paused = |a: &str| Body::AgentState { agent: AgentId(a.into()), state: AgentState::Paused };
    assert_eq!(
        tail,
        [
            cut_short("z", "partial"),
            cut_short("c", "more"),
            Body::RequestClosed { request: RequestId("q".into()), answer: "expired".into() },
            Body::RunEnded {
                run: RunId("r".into()),
                outcome: Outcome::Interrupted,
                error: Some("the host ended meanwhile".into()),
                limit: None
            },
            paused("a"),
            paused("asks"),
        ]
    );
    assert!(!j.session(&s).unwrap().unwrap().running);
    assert_eq!(j.recover(10).unwrap().0, 0, "recovery is idempotent");
    let r = Reader::open(&p).unwrap();
    assert_eq!(r.ending(&s, 10).unwrap(), Some((20, vec![])));
    assert_eq!(r.ending(&done, 10).unwrap(), Some((1, vec![])));
    assert_eq!(r.ending(&SessionId::new(), 10).unwrap(), None);
}

fn begins(seq: u64, r: &str, a: &str) -> Event {
    let (run, agent) = (RunId(r.into()), AgentId(a.into()));
    ev(seq, Body::RunStarted { run, agent, why: None })
}
fn says(seq: u64, i: &str, r: &str, a: &str, by: &str) -> [Event; 2] {
    let item = ItemId(i.into());
    let start = Body::ItemStarted {
        item: item.clone(),
        run: RunId(r.into()),
        agent: AgentId(a.into()),
        kind: ItemKind::Prompt,
        name: by.into(),
        args: None,
        args_cut: 0,
        key: None,
        with: Vec::new(),
    };
    let text = format!("said {i}");
    let outcome = Outcome::Completed;
    let end = Body::ItemEnded { item, outcome, text, result: None, result_cut: 0 };
    [ev(seq, start), ev(seq + 1, end)]
}

/// Whoever was cut short waits for its person from the same commit on; whoever was stopped does not,
/// nor one whose teller was at work too.
#[test]
fn what_was_cut_short_is_kept_for_its_person() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let s = SessionId("s".into());
    let a = |a: &str| AgentId(a.into());
    let mut j = Journal::open(&p).unwrap();
    j.create(&s, "T", None, 1).unwrap();
    // `replay` is not set up.
    for x in ["asks", "works", "stopped", "told", "helps", "done"] {
        j.put_agent(&s, &a(x), "{}").unwrap();
    }
    let mut all = Vec::new();
    for (n, x) in (2..).step_by(2).zip(["works", "stopped", "told", "helps", "replay", "a", "done"])
    {
        all.push(begins(n, &format!("r_{x}"), x));
        all.push(state(n + 1, x, AgentState::Running));
    }
    all.push(asks(16, "q"));
    all.push(ev(17, Body::RunStopping { run: RunId("r_stopped".into()) }));
    let (run, outcome) = (RunId("r_done".into()), Outcome::Completed);
    all.push(ev(18, Body::RunEnded { run, outcome, error: None, limit: None }));
    all.push(state(19, "done", AgentState::Done));
    j.append(&s, &all).unwrap();
    j.put_agent(&s, &a("a"), "{}").unwrap();
    // One that works told `told`; one that has ended told `helps`.
    j.put_owed(&s, &a("works"), &RunId("r_told".into()), &a("told")).unwrap();
    j.put_owed(&s, &a("done"), &RunId("r_helps".into()), &a("helps")).unwrap();
    j.put_unseen(&s, &a("works"), "finished", "before", 1).unwrap();
    j.recover(9).unwrap();
    let r = Reader::open(&p).unwrap();
    let mut seen: Vec<_> =
        r.unseen().unwrap().into_iter().map(|u| (u.agent.0, u.kind, u.words, u.at)).collect();
    seen.sort();
    let one = |a: &str, words: &str| (a.into(), "cut".into(), format!("r_{a}\n{words}"), 9);
    let worked = "The host ended while it worked.";
    assert_eq!(
        seen,
        [
            one("a", "What it asked can no longer be answered."),
            one("helps", worked),
            one("works", worked)
        ]
    );
    let of = |x: &str| r.last_run(&s, &a(x)).unwrap().unwrap().outcome;
    assert_eq!(of("stopped"), Some(Outcome::Cancelled));
    assert_eq!(of("told"), Some(Outcome::Interrupted));
    // It is ended once: another host finds nothing to end and says nothing twice.
    j.drop_unseen(&s, &a("a")).unwrap();
    j.recover(10).unwrap();
    assert_eq!(r.unseen().unwrap().len(), 2);
}

#[test]
fn the_last_run_of_an_agent_and_what_was_said_to_it() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let s = SessionId("s".into());
    let mut j = Journal::open(&p).unwrap();
    j.create(&s, "T", None, 1).unwrap();
    let end = |seq, r: &str, outcome| {
        ev(seq, Body::RunEnded { run: RunId(r.into()), outcome, error: None, limit: None })
    };
    let r = Reader::open(&p).unwrap();
    let last = |a: &str| {
        let l = r.last_run(&s, &AgentId(a.into())).unwrap();
        l.map(|l| (l.run.0, l.outcome, l.prompt))
    };
    assert_eq!(last("a"), None);
    let mut all = vec![begins(2, "r1", "a")];
    all.extend(says(3, "i1", "r1", "a", ""));
    all.extend(says(5, "i2", "r1", "a", ""));
    all.push(end(7, "r1", Outcome::Completed));
    j.append(&s, &all).unwrap();
    assert_eq!(last("a"), Some(("r1".into(), Some(Outcome::Completed), Some("said i2".into()))));
    // One nobody's word began: what was said last was said before. An agent's word is no person's.
    let mut all = vec![begins(8, "r2", "a")];
    all.extend(says(9, "i3", "r2", "a", "Builder"));
    all.push(begins(11, "r3", "b"));
    j.append(&s, &all).unwrap();
    assert_eq!(last("a"), Some(("r2".into(), None, Some("said i2".into()))));
    assert_eq!(last("b"), Some(("r3".into(), None, None)));
}

/// The host was killed while questions waited for their person, one of them after its run: the program
/// that asked is gone, and they are said to be over.
#[test]
fn recovery_ends_what_an_agent_wanted_to_know() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let s = SessionId::new();
    let asked = |seq, q: &str| {
        let ask = Ask { id: "1".into(), text: "Which?".into(), own: true, ..Ask::default() };
        let body = Body::QuestionOpened {
            question: QuestionId(q.into()),
            agent: AgentId("a".into()),
            run: None,
            asks: vec![ask],
            digest: "d".into(),
        };
        ev(seq, body)
    };
    let closed =
        |q: &str, how| Body::QuestionClosed { question: QuestionId(q.into()), how, said: vec![] };
    {
        let mut j = Journal::open(&p).unwrap();
        j.create(&s, "T", None, 1).unwrap();
        let answered = ev(4, closed("answered", questions::Closed::Answered));
        j.append(&s, &[asked(2, "answered"), asked(3, "open"), answered]).unwrap();
    }
    let mut j = Journal::open(&p).unwrap();
    assert_eq!(j.recover(9).unwrap().0, 1);
    let tail: Vec<_> = j.read(&s, 4, ALL).unwrap().into_iter().map(|e| e.body).collect();
    assert_eq!(tail, [closed("open", questions::Closed::Expired)]);
    assert_eq!(j.recover(10).unwrap().0, 0);
}

/// Damages one event behind the journal's back.
fn damage(p: &std::path::Path, s: &SessionId, seq: i64, body: &str) {
    let c = rusqlite::Connection::open(p).unwrap();
    let n = c
        .execute(
            "update event set body=? where session=? and seq=?",
            rusqlite::params![body, s.0, seq],
        )
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn a_damaged_event_costs_what_needs_it_and_nothing_else() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let ids: Vec<_> = ["a", "b", "c", "d"].into_iter().map(|s| SessionId(s.into())).collect();
    {
        let mut j = Journal::open(&p).unwrap();
        for s in &ids {
            j.create(s, "T", None, 1).unwrap();
            let texts = ["x", "y", "z", "!"];
            let deltas = texts.iter().zip(4..).map(|(t, n)| delta(n, "i", t));
            let events: Vec<_> = [run(2), started(3, "i")].into_iter().chain(deltas).collect();
            j.append(s, &events).unwrap();
        }
    }
    // Old history of a; unfinished text of b; the list of what is open in d. None of it keeps the
    // others from opening, and text that can be read is not lost with text that cannot.
    damage(&p, &ids[0], 2, r#"{"type":"run.started"}"#);
    damage(&p, &ids[1], 5, "{");
    damage(&p, &ids[1], 6, "[]");
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute("update open set kind=9 where session='d'", []).unwrap();
    let mut j = Journal::open(&p).unwrap();
    let (n, failed) = j.recover(9).unwrap();
    assert_eq!(n, 3, "recovery reads what is open, not the history");
    assert_eq!(failed.iter().map(|(s, _)| s).collect::<Vec<_>>(), [&ids[3]]);
    assert_eq!(j.read(&ids[2], 7, ALL).unwrap()[0].body, cut_short("i", "xyz!"));
    let lost = "x\n[a part of this is damaged and could not be read]\n!";
    assert_eq!(j.read(&ids[1], 7, ALL).unwrap()[0].body, cut_short("i", lost));
    let whole: Vec<_> = j.read(&ids[1], 0, ALL).unwrap().iter().map(|e| e.seq).collect();
    assert_eq!(whole, [1, 2, 3, 8, 9], "the damaged part has gone with the others");
    // What lies before the damage is readable; then it is an error, every time.
    let r = Reader::open(&p).unwrap();
    for _ in 0..2 {
        let page = r.read(&ids[0], 0, ALL).unwrap();
        assert_eq!(page.iter().map(|e| e.seq).collect::<Vec<_>>(), [1]);
        assert!(matches!(r.read(&ids[0], 1, ALL), Err(Error::Damaged(_))));
    }
    assert!(!r.read(&ids[0], 2, ALL).unwrap().is_empty());
}

#[test]
fn a_page_is_bounded_by_bytes_and_never_empty() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let mut j = Journal::open(&p).unwrap();
    let s = SessionId::new();
    j.create(&s, "T", None, 1).unwrap();
    let text = "x".repeat(1000);
    let events: Vec<_> = (2..102).map(|n| delta(n, "i", &text)).collect();
    j.append(&s, &events).unwrap();
    let r = Reader::open(&p).unwrap();
    let (mut after, mut seen) = (0, 0);
    loop {
        let page = r.read(&s, after, 5000).unwrap();
        let Some(last) = page.last() else { break };
        after = last.seq;
        seen += page.len();
        let size: usize = page.iter().map(axiom_proto::limits::encoded_len).sum();
        assert!(size <= 5000, "{size}");
    }
    assert_eq!(seen, 101);
    assert_eq!(r.read(&s, 5, 1).unwrap().len(), 1, "one event is a page, however long");
}

#[test]
fn a_reader_sees_every_commit_and_writes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let mut j = Journal::open(&p).unwrap();
    let r = Reader::open(&p).unwrap();
    let mut ids = Vec::new();
    for n in 0..5 {
        let s = SessionId::new();
        j.create(&s, &format!("T{n}"), None, n).unwrap();
        assert_eq!(r.read(&s, 0, ALL).unwrap().len(), 1);
        ids.insert(0, s);
    }
    let list = |limit, offset| -> Vec<_> {
        r.sessions(limit, offset).unwrap().into_iter().map(|s| s.id).collect()
    };
    assert_eq!(list(9, 0), ids, "newest first");
    assert_eq!([list(2, 0), list(2, 2), list(2, 4), list(2, 6)].concat(), ids);
    assert_eq!(list(0, 0), []);
    r.check().unwrap();
}

#[test]
fn schema_1_is_brought_forward() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute_batch(
        r#"pragma journal_mode=WAL;
        create table session(
          id text primary key, title text not null, workspace text,
          created integer not null, updated integer not null,
          last_seq integer not null, open_runs integer not null default 0);
        create table event(
          session text not null references session(id) on delete cascade,
          seq integer not null, at integer not null,
          delta_of text, body text not null,
          primary key(session, seq)) without rowid;
        create index event_delta on event(session, delta_of) where delta_of is not null;
        insert into session values('s','T',null,1,1,5,1), ('t','U','/w',1,1,3,0);
        insert into event values
          ('s',1,1,null,'{"type":"session.created","title":"T"}'),
          ('s',2,1,null,'{"type":"run.started","run":"r","agent":"a"}'),
          ('s',3,1,null,'{"type":"agent.state","agent":"a","state":"running"}'),
          ('s',4,1,null,'{"type":"item.started","item":"i","run":"r","agent":"a","kind":"prose"}'),
          ('s',5,1,'i','{"type":"item.delta","item":"i","text":"half"}'),
          ('t',1,1,null,'{"type":"session.created","title":"U"}'),
          ('t',2,1,null,'{"type":"run.started","run":"k","agent":"a"}'),
          ('t',3,1,null,'{"type":"run.ended","run":"k","outcome":"completed"}');
        pragma user_version=1;"#,
    )
    .unwrap();
    drop(c);
    for _ in 0..2 {
        let j = Journal::open(&p).unwrap();
        let running: Vec<_> = j.sessions(9, 0).unwrap().iter().map(|s| s.running).collect();
        assert_eq!(running, [false, true]);
    }
    let mut j = Journal::open(&p).unwrap();
    let s = SessionId("s".into());
    assert_eq!(j.recover(9).unwrap().0, 1);
    let tail: Vec<_> = j.read(&s, 5, ALL).unwrap().into_iter().map(|e| e.body).collect();
    assert_eq!(tail[0], cut_short("i", "half"));
    assert!(matches!(tail[1], Body::RunEnded { .. }));
    assert!(matches!(tail[2], Body::AgentState { state: AgentState::Paused, .. }));
}

#[cfg(unix)]
#[test]
fn the_files_are_private_even_if_they_were_not() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let mode = |n: &str| std::fs::metadata(d.path().join(n)).unwrap().permissions().mode() & 0o777;
    let p = d.path().join("j.db");
    let j = Journal::open(&p).unwrap();
    for n in ["j.db", "j.db-wal", "j.db-shm"] {
        assert_eq!(mode(n), 0o600, "{n}");
        let open = std::fs::Permissions::from_mode(0o644);
        std::fs::set_permissions(d.path().join(n), open).unwrap();
    }
    let again = Journal::open(&p).unwrap();
    for n in ["j.db", "j.db-wal", "j.db-shm"] {
        assert_eq!(mode(n), 0o600, "{n}");
    }
    drop((j, again));
}

#[test]
fn old_rows_that_nest_too_deep_are_cut_though_they_are_short() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let s = SessionId::new();
    let mut j = Journal::open(&p).unwrap();
    j.create(&s, "T", None, 1).unwrap();
    for n in [60, 100, 120] {
        let args = format!("{}{}", "[".repeat(n), "]".repeat(n));
        let body = format!(
            r#"{{"type":"item.started","item":"i","run":"r","agent":"a","kind":"tool","args":{args}}}"#
        );
        damage(&p, &s, 1, &body);
        let event = j.read(&s, 0, ALL).unwrap().remove(0);
        let Body::ItemStarted { args, args_cut, .. } = &event.body else { panic!() };
        assert_eq!(
            (args.is_none(), *args_cut),
            if n > 64 { (true, 2 * n as u64) } else { (false, 0) }
        );
        // As it goes over the wire, a client can read it.
        let m = Message::Events { session: s.clone(), events: vec![event] };
        serde_json::from_str::<Message>(&serde_json::to_string(&m).unwrap()).unwrap();
    }
}

#[test]
fn old_rows_over_the_limits_are_cut_when_read() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let s = SessionId::new();
    let mut j = Journal::open(&p).unwrap();
    j.create(&s, "T", None, 1).unwrap();
    let long = serde_json::to_string(&Body::ItemEnded {
        item: ItemId("i".into()),
        outcome: Outcome::Completed,
        text: "\0".repeat(3 << 20),
        result: None,
        result_cut: 0,
    });
    damage(&p, &s, 1, &long.unwrap());
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute("update session set title=?1, workspace=?1", ["/".repeat(5 << 20)]).unwrap();
    let e = &j.read(&s, 0, ALL).unwrap()[0];
    assert!(axiom_proto::limits::encoded_len(e) < MAX_LINE);
    assert!(axiom_proto::limits::encoded_len(&j.sessions(9, 0).unwrap()) < 8000);
}

#[test]
fn a_newer_schema_is_refused_and_left_alone() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    drop(Journal::open(&p).unwrap());
    let c = rusqlite::Connection::open(&p).unwrap();
    c.pragma_update(None, "user_version", 99).unwrap();
    drop(c);
    assert!(matches!(Journal::open(&p), Err(Error::TooNew(99))));
}

#[test]
fn a_damaged_file_is_an_error_not_a_fresh_journal() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    std::fs::write(&p, vec![7u8; 9000]).unwrap();
    assert!(Journal::open(&p).is_err());
    assert_eq!(std::fs::read(&p).unwrap().len(), 9000, "the file is untouched");
}

#[test]
fn a_damaged_page_is_found_by_the_check() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let s = SessionId::new();
    let mut j = Journal::open(&p).unwrap();
    j.create(&s, "T", None, 1).unwrap();
    let events: Vec<_> = (2..200).map(|n| delta(n, "i", &"x".repeat(500))).collect();
    j.append(&s, &events).unwrap();
    drop(j); // the last connection folds the WAL into the file
    Reader::open(&p).unwrap().check().unwrap();
    let mut bytes = std::fs::read(&p).unwrap();
    let middle = bytes.len() / 2 / 4096 * 4096;
    bytes[middle..middle + 4096].fill(7);
    std::fs::write(&p, bytes).unwrap();
    assert!(Reader::open(&p).unwrap().check().is_err());
}

#[test]
fn sessions_do_not_see_each_other() {
    let mut j = Journal::in_memory().unwrap();
    let (a, b) = (SessionId::new(), SessionId::new());
    j.create(&a, "A", None, 1).unwrap();
    j.create(&b, "B", None, 2).unwrap();
    j.append(&a, &[started(2, "i"), delta(3, "i", "x")]).unwrap();
    assert_eq!(j.read(&b, 0, ALL).unwrap().len(), 1);
    assert!(j.delete(&a).unwrap());
    assert!(j.read(&a, 0, ALL).unwrap().is_empty());
    assert_eq!(j.sessions(9, 0).unwrap().len(), 1);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]
    /// However the events are cut into commits, the journal reads the same.
    #[test]
    fn commits_do_not_matter(cuts in proptest::collection::vec(1usize..6, 1..40), ends in any::<bool>()) {
        let mut events = vec![run(2), started(3, "i")];
        for n in 0..30u64 { events.push(delta(4 + n, "i", &format!("t{n}"))); }
        if ends {
            events.push(ev(34, Body::ItemEnded { item: ItemId("i".into()), outcome: Outcome::Completed, text: "all".into(), result: None, result_cut: 0 }));
        }
        let s = SessionId("s".into());
        let mut whole = Journal::in_memory().unwrap();
        whole.create(&s, "T", None, 1).unwrap();
        whole.append(&s, &events).unwrap();
        let mut cut = Journal::in_memory().unwrap();
        cut.create(&s, "T", None, 1).unwrap();
        let (mut at, mut k) = (0, 0);
        while at < events.len() {
            let n = cuts[k % cuts.len()].min(events.len() - at);
            cut.append(&s, &events[at..at + n]).unwrap();
            at += n; k += 1;
        }
        prop_assert_eq!(whole.read(&s, 0, ALL).unwrap(), cut.read(&s, 0, ALL).unwrap());
    }
}

#[test]
fn what_the_host_needs_is_kept_beside_the_events() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j");
    let mut j = Journal::open(&p).unwrap();
    let (s, t) = (SessionId::new(), SessionId::new());
    for x in [&s, &t] {
        j.create(x, "t", None, 1).unwrap();
    }
    let (a, b) = (AgentId("a".into()), AgentId("b".into()));
    j.put_agent(&s, &a, "one").unwrap();
    j.put_agent(&s, &a, "two").unwrap();
    j.put_agent(&s, &b, "b").unwrap();
    assert_eq!(j.last_audit().unwrap(), None);
    j.put_audit(1, "e1").unwrap();
    j.put_audit(2, "e2").unwrap();
    for n in [0, 2, 4] {
        assert!(j.put_audit(n, "x").is_err());
    }
    drop(j);
    let mut j = Journal::open(&p).unwrap();
    let r = Reader::open(&p).unwrap();
    assert_eq!(r.agents(&s).unwrap(), [(a.clone(), "two".into()), (b.clone(), "b".into())]);
    assert!(r.agents(&t).unwrap().is_empty());
    assert_eq!(r.audit(0, 10).unwrap(), ["e1", "e2"]);
    assert_eq!(r.audit(1, 10).unwrap(), ["e2"]);
    assert_eq!(j.last_audit().unwrap().as_deref(), Some("e2"));
    j.delete(&s).unwrap();
    assert!(r.agents(&s).unwrap().is_empty());
    assert_eq!(r.audit(0, 10).unwrap().len(), 2, "what was done stays on record");
}

#[test]
fn schema_2_is_brought_forward() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute_batch(
        r#"pragma journal_mode=WAL;
        create table session(
          id text primary key, title text not null, workspace text,
          created integer not null, updated integer not null, last_seq integer not null);
        create table event(
          session text not null references session(id) on delete cascade,
          seq integer not null, at integer not null, delta_of text, body text not null,
          primary key(session, seq)) without rowid;
        create index event_delta on event(session, delta_of) where delta_of is not null;
        create table open(
          session text not null references session(id) on delete cascade,
          kind integer not null, id text not null, seq integer not null,
          primary key(session, kind, id)) without rowid;
        insert into session values('s','T',null,1,1,2);
        insert into event values
          ('s',1,1,null,'{"type":"session.created","title":"T"}'),
          ('s',2,1,null,'{"type":"run.started","run":"r","agent":"a"}');
        insert into open values('s',2,'r',2);
        pragma user_version=2;"#,
    )
    .unwrap();
    drop(c);
    let s = SessionId("s".into());
    for n in 0..2 {
        let mut j = Journal::open(&p).unwrap();
        assert_eq!(j.read(&s, 0, ALL).unwrap().len(), 2);
        assert!(j.session(&s).unwrap().unwrap().running);
        j.put_agent(&s, &AgentId(format!("a{n}")), "x").unwrap();
    }
    assert_eq!(Reader::open(&p).unwrap().agents(&s).unwrap().len(), 2);
    assert_eq!(Journal::open(&p).unwrap().recover(9).unwrap().0, 1);
}

/// From 4, in which there were no places to branch at.
#[test]
fn schema_4_is_brought_forward() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let s = SessionId("s".into());
    let a = AgentId("a".into());
    {
        let mut j = Journal::open(&p).unwrap();
        j.create(&s, "t", None, 1).unwrap();
        j.put_owed(&s, &a, &RunId("r".into()), &a).unwrap();
    }
    let c = rusqlite::Connection::open(&p).unwrap();
    // A turn of the conversation of an agent of Axiom's own loop, as there were before 0023.
    c.execute_batch(
        "insert into message(session, agent, n, body) values('s', 'a', 0, 'm');
         drop table usage; drop table usage_run; drop table usage_total;
         drop table usage_brought; drop table cut; drop table arranged;
         drop table said; drop table said_fts; drop table said_left; drop table gone;
         pragma user_version=4;",
    )
    .unwrap();
    drop(c);
    for _ in 0..2 {
        drop(Journal::open(&p).unwrap());
        let r = Reader::open(&p).unwrap();
        assert_eq!(r.owed(&s, &a).unwrap().len(), 1);
        let c = rusqlite::Connection::open(&p).unwrap();
        let count = |t: &str| -> i64 {
            c.query_row(&format!("select count(*) from {t}"), [], |r| r.get(0)).unwrap()
        };
        assert_eq!((count("message"), count("cut")), (1, 0));
    }
}

#[test]
fn what_was_said_waits_until_it_is_heard() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j");
    let mut j = Journal::open(&p).unwrap();
    let s = SessionId::new();
    j.create(&s, "t", None, 1).unwrap();
    let (a, b) = (AgentId("a".into()), AgentId("b".into()));
    let i = |n: &str| ItemId(n.into());
    for (x, t) in [("i1", "one"), ("i2", "two"), ("i3", "three")] {
        j.put_pending(&s, &a, &i(x), t).unwrap();
    }
    j.put_pending(&s, &b, &i("k"), "other").unwrap();
    let r = Reader::open(&p).unwrap();
    let texts =
        |a: &AgentId| r.pending(&s, a).unwrap().into_iter().map(|(_, t)| t).collect::<Vec<_>>();
    assert_eq!(texts(&a), ["one", "two", "three"]);
    assert_eq!(j.heard(&s, &a, &[i("i2")]).unwrap(), [(2, i("i2"))]);
    assert_eq!(texts(&a), ["one", "three"]);
    j.put_pending(&s, &a, &i("i4"), "four").unwrap();
    assert_eq!(texts(&a), ["one", "three", "four"]);
    assert_eq!(texts(&b), ["other"]);
    assert_eq!(
        j.heard(&s, &a, &[i("i1"), i("nobody"), i("i4")]).unwrap(),
        [(1, i("i1")), (4, i("i4"))],
        "those that waited"
    );
    assert_eq!((texts(&a), texts(&b)), (vec!["three".to_string()], vec!["other".to_string()]));
    j.put_agent(&s, &a, "x").unwrap();
    j.remove_agent(&s, &a).unwrap();
    assert!(r.agents(&s).unwrap().is_empty());
    j.delete(&s).unwrap();
    assert!(texts(&a).is_empty());
}

#[test]
fn what_waits_is_taken_back_or_heard_and_never_both() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j");
    let mut j = Journal::open(&p).unwrap();
    let s = SessionId::new();
    j.create(&s, "t", None, 1).unwrap();
    let (a, b) = (AgentId("a".into()), AgentId("b".into()));
    let i = |n: &str| ItemId(n.into());
    for (x, t) in [("i1", "one"), ("i2", "two"), ("i3", "three")] {
        j.put_pending(&s, &a, &i(x), t).unwrap();
    }
    assert_eq!(j.take_back(&s, &b, &i("i1")).unwrap(), None, "of another agent");
    assert_eq!(j.take_back(&SessionId::new(), &a, &i("i1")).unwrap(), None);
    assert_eq!(j.take_back(&s, &a, &i("i1")).unwrap().as_deref(), Some("one"));
    assert_eq!(j.take_back(&s, &a, &i("i1")).unwrap(), None, "once");
    // Taken back, it is not heard.
    let r = Reader::open(&p).unwrap();
    assert_eq!(j.heard(&s, &a, &[i("i1"), i("i2")]).unwrap(), [(2, i("i2"))]);
    // Heard, it is not taken back.
    assert_eq!(j.take_back(&s, &a, &i("i2")).unwrap(), None);
    assert_eq!(j.heard(&s, &a, &[i("i3")]).unwrap(), [(3, i("i3"))]);
    assert_eq!(j.take_back(&s, &a, &i("i3")).unwrap(), None);
    assert!(r.pending(&s, &a).unwrap().is_empty());
}

/// What a program did not take after all waits where it stood, whatever was said in between.
#[test]
fn what_was_not_heard_after_all_keeps_its_place() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j");
    let mut j = Journal::open(&p).unwrap();
    let s = SessionId::new();
    j.create(&s, "t", None, 1).unwrap();
    let a = AgentId("a".into());
    let i = |n: &str| ItemId(n.into());
    let r = Reader::open(&p).unwrap();
    let texts = || r.pending(&s, &a).unwrap().into_iter().map(|(_, t)| t).collect::<Vec<_>>();
    // All that waited is heard, so that the numbers begin anew.
    for before in [vec![("i1", "one")], vec![("i1", "one"), ("i2", "two")]] {
        for (x, t) in &before {
            j.put_pending(&s, &a, &i(x), t).unwrap();
        }
        let items: Vec<ItemId> = before.iter().map(|(x, _)| i(x)).collect();
        let heard = j.heard(&s, &a, &items).unwrap();
        for (x, t) in [("n1", "new"), ("n2", "newer")] {
            j.put_pending(&s, &a, &i(x), t).unwrap();
        }
        let again: Vec<(u64, ItemId, String)> = heard
            .into_iter()
            .zip(&before)
            .map(|((n, item), (_, t))| (n, item, (*t).to_owned()))
            .collect();
        j.unheard(&s, &a, &again).unwrap();
        let mut want: Vec<&str> = before.iter().map(|b| b.1).collect();
        want.extend(["new", "newer"]);
        assert_eq!(texts(), want);
        let all: Vec<ItemId> =
            r.pending(&s, &a).unwrap().into_iter().map(|(item, _)| item).collect();
        assert_eq!(j.heard(&s, &a, &all).unwrap().len(), want.len());
    }
    // Between others, where nobody took its place.
    for (x, t) in [("i1", "one"), ("i2", "two"), ("i3", "three")] {
        j.put_pending(&s, &a, &i(x), t).unwrap();
    }
    let two = j.heard(&s, &a, &[i("i2")]).unwrap().remove(0);
    j.unheard(&s, &a, &[(two.0, two.1, "two".into())]).unwrap();
    assert_eq!(texts(), ["one", "two", "three"]);
}

#[test]
fn the_last_events_with_some_words_are_found() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j");
    let mut j = Journal::open(&p).unwrap();
    let s = SessionId::new();
    j.create(&s, "t", None, 1).unwrap();
    let title = |seq, t: &str| Event {
        seq,
        at: seq,
        body: Body::SessionTitled { title: t.into(), person: false },
    };
    j.append(&s, &[title(2, "red 100%"), title(3, "blue"), title(4, "red_")]).unwrap();
    let r = Reader::open(&p).unwrap();
    let found = |words: &str, among| r.last_with(&s, words, among, 1000).unwrap();
    let is = |t: &str| Body::SessionTitled { title: t.into(), person: false };
    assert_eq!(found("red", 10), [is("red_"), is("red 100%")], "the last first");
    assert_eq!(found("red", 2), [is("red_")], "of the last two");
    assert_eq!(found("100%", 10), [is("red 100%")], "as they are, not as a pattern");
    assert!(r.last_with(&SessionId::new(), "red", 10, 1000).unwrap().is_empty());
    assert!(r.last_with(&s, "red", 10, 20).unwrap().is_empty(), "too long");
}

#[test]
fn the_last_frames_are_kept() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let mut j = Journal::open(&p).unwrap();
    let s = SessionId::new();
    j.create(&s, "t", None, 1).unwrap();
    let (a, b) = (AgentId("a".into()), AgentId("b".into()));
    let r = Reader::open(&p).unwrap();
    j.put_frames(&s, &b, &[(1, "other".into())]).unwrap();
    let most = axiom_journal::FRAMES;
    for n in 0..most + 10 {
        j.put_frames(&s, &a, &[(n, format!("{n}"))]).unwrap();
    }
    let all = r.frames(&s, &a).unwrap();
    assert_eq!(all.len() as u64, most);
    assert_eq!((all[0].as_str(), all.last().unwrap().clone()), ("10", format!("{}", most + 9)));
    let more: Vec<_> = (0..3).map(|n| (n, format!("x{n}"))).collect();
    j.put_frames(&s, &a, &more).unwrap();
    assert_eq!(r.frames(&s, &a).unwrap().last().unwrap(), "x2");
    assert_eq!(r.frames(&s, &a).unwrap().len() as u64, most);
    assert_eq!(r.frames(&s, &b).unwrap(), ["other"]);
    j.delete(&s).unwrap();
    assert!(r.frames(&s, &b).unwrap().is_empty());
}

#[test]
fn the_record_of_one_session_the_last_first() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j");
    let mut j = Journal::open(&p).unwrap();
    let body = |s: &str, n: u64| format!(r#"{{"seq":{n},"session":"{s}"}}"#);
    for (n, s) in ["s", "t", "s", "s"].into_iter().enumerate() {
        let n = n as u64 + 1;
        j.put_audit(n, &body(s, n)).unwrap();
    }
    let r = Reader::open(&p).unwrap();
    let of = |s: &str, before, most| r.audit_of(&SessionId(s.into()), before, most).unwrap();
    assert_eq!(of("s", None, 10), [body("s", 4), body("s", 3), body("s", 1)]);
    assert_eq!(of("s", None, 2), [body("s", 4), body("s", 3)]);
    assert_eq!(of("s", Some(3), 10), [body("s", 1)]);
    assert_eq!(of("t", None, 10), [body("t", 2)]);
    assert!(of("u", None, 10).is_empty());
}

#[test]
fn a_session_comes_whole_or_not_at_all() {
    let mut j = Journal::in_memory().unwrap();
    let (id, a) = (SessionId("s_b".into()), AgentId("a".into()));
    let first = |at| Event {
        seq: 1,
        at,
        body: Body::SessionCreated { title: "T".into(), workspace: Some("/w".into()) },
    };
    let titled =
        |seq| Event { seq, at: 20, body: Body::SessionTitled { title: "U".into(), person: false } };
    // A number is missing: nothing of it is there, and it can come again.
    assert!(j.bring(&id, &[first(10), titled(3)], &a, "{}").is_err());
    assert_eq!(j.session(&id).unwrap(), None);
    assert!(j.bring(&id, &[titled(1)], &a, "{}").is_err());
    let done = Event {
        seq: 3,
        at: 25,
        body: Body::AgentState { agent: a.clone(), state: AgentState::Done },
    };
    assert!(j.bring(&id, &[first(10), titled(2), done], &a, "{}").unwrap());
    let s = j.session(&id).unwrap().unwrap();
    assert_eq!((s.title.as_str(), s.created, s.updated, s.last_seq), ("U", 10, 25, 3));
    // The second time changes nothing.
    assert!(!j.bring(&id, &[first(99)], &a, "other").unwrap());
    assert_eq!(j.session(&id).unwrap().unwrap(), s);
    assert_eq!(j.read(&id, 0, usize::MAX).unwrap().len(), 3);
}

/// From 5, in which nothing was kept of how a person arranges their sessions.
#[test]
fn schema_5_is_brought_forward() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j.db");
    let s = SessionId("s".into());
    Journal::open(&p).unwrap().create(&s, "t", None, 1).unwrap();
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute_batch(
        "insert into cut(session, agent, item, n, kept) values('s', 'a', 'i', 1, 1);
         drop table usage; drop table usage_run; drop table usage_total;
         drop table usage_brought; drop table arranged;
         drop table said; drop table said_fts; drop table said_left; drop table gone;
         pragma user_version=5;",
    )
    .unwrap();
    drop(c);
    for _ in 0..2 {
        let j = Journal::open(&p).unwrap();
        assert_eq!(j.session(&s).unwrap().unwrap().arranged, Arranged::default());
        let c = rusqlite::Connection::open(&p).unwrap();
        let one = |q: &str| c.query_row(q, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(one("select count(*) from cut"), 1, "what was there is there");
        assert_eq!(one("pragma user_version"), 7);
    }
}

fn arranged(j: &Journal, s: &SessionId) -> Arranged {
    j.session(s).unwrap().unwrap().arranged
}
fn place(after: Option<&SessionId>) -> Arrange {
    Arrange::Place { after: after.cloned() }
}

#[test]
fn a_title_is_no_work() {
    let mut j = Journal::in_memory().unwrap();
    let s = SessionId::new();
    j.create(&s, "t", None, 10).unwrap();
    let titled = |seq, at, person| Event {
        seq,
        at,
        body: Body::SessionTitled { title: format!("t{seq}"), person },
    };
    j.append(&s, &[titled(2, 20, true)]).unwrap();
    let i = j.session(&s).unwrap().unwrap();
    assert_eq!((i.title.as_str(), i.last_seq, i.updated), ("t2", 2, 10));
    assert_eq!(i.arranged.titled_by.as_deref(), Some(PERSON));
    // With something else, it is as old as that.
    let state = Body::AgentState { agent: AgentId::new(), state: AgentState::Done };
    j.append(&s, &[Event { seq: 3, at: 30, body: state }, titled(4, 40, false)]).unwrap();
    let i = j.session(&s).unwrap().unwrap();
    assert_eq!((i.last_seq, i.updated, i.arranged), (4, 30, Arranged::default()));
}

#[test]
fn sessions_are_arranged_and_put_back() {
    let mut j = Journal::in_memory().unwrap();
    let ids: Vec<SessionId> = (0..3).map(|_| SessionId::new()).collect();
    for s in &ids {
        j.create(s, "t", None, 10).unwrap();
    }
    let [a, b, c] = &ids[..] else { panic!() };
    let order = |j: &Journal| {
        let mut all: Vec<_> = j.sessions(9, 0).unwrap();
        all.retain(|s| s.arranged.pinned);
        all.sort_by(|x, y| x.arranged.place.cmp(&y.arranged.place));
        all.into_iter().map(|s| s.id).collect::<Vec<_>>()
    };
    let was = j.arrange(&ids, &Arrange::Pin {}, 50).unwrap();
    assert!(was.iter().all(|w| w.was == Arranged::default() && w.revision == 1), "{was:?}");
    assert_eq!(order(&j), ids);
    let moved = j.arrange(from_ref(c), &place(None), 51).unwrap();
    assert_eq!(order(&j), [c.clone(), a.clone(), b.clone()]);
    j.arrange(from_ref(c), &place(Some(a)), 52).unwrap();
    assert_eq!(order(&j), [a.clone(), c.clone(), b.clone()]);
    // It was moved again since: what came before that is not put back.
    let r = j.arrange(&[], &Arrange::Restore { before: moved }, 53);
    assert!(matches!(r, Err(Error::Refused(_))), "{r:?}");

    let aside = j.arrange(&[a.clone(), b.clone()], &Arrange::Aside {}, 60).unwrap();
    assert_eq!((arranged(&j, a).aside, arranged(&j, a).pinned), (Some(60), true));
    // One or the other.
    j.arrange(from_ref(b), &Arrange::Snooze { until: Some(99) }, 61).unwrap();
    let is = arranged(&j, b);
    assert_eq!((is.aside, is.snoozed_at, is.snoozed_until), (None, Some(61), Some(99)));
    // Neither is put back when one of them cannot be.
    assert!(j.arrange(&[], &Arrange::Restore { before: aside.clone() }, 62).is_err());
    assert_eq!(arranged(&j, a).aside, Some(60));
    // A title that came between is kept, and is in nobody's way.
    let named = Body::SessionTitled { title: "n".into(), person: true };
    j.append(a, &[Event { seq: 2, at: 63, body: named }]).unwrap();
    let again = j.arrange(&[], &Arrange::Restore { before: aside[..1].to_vec() }, 64).unwrap();
    assert_eq!(again[0].was.aside, Some(60));
    let is = arranged(&j, a);
    assert_eq!((is.aside, is.pinned, is.titled_by.as_deref()), (None, true, Some(PERSON)));
    j.arrange(from_ref(b), &Arrange::Wake {}, 65).unwrap();
    assert_eq!(arranged(&j, b).snoozed_at, None);
    // None of this is work, or history.
    let i = j.session(b).unwrap().unwrap();
    assert_eq!((i.updated, i.last_seq), (10, 1));

    let none = SessionId("none".into());
    let r = j.arrange(&[c.clone(), none], &Arrange::Unpin {}, 66);
    assert!(matches!(r, Err(Error::NoSession(_))), "{r:?}");
    assert!(arranged(&j, c).pinned, "all or none");
    j.arrange(from_ref(c), &Arrange::Unpin {}, 66).unwrap();
    assert!(j.arrange(from_ref(c), &place(None), 67).is_err());
    assert!(j.arrange(from_ref(a), &place(Some(c)), 67).is_err());
    assert_eq!(j.arrange(from_ref(c), &Arrange::Unpin {}, 68).unwrap()[0].revision, 4, "no change");
}

#[test]
fn places_are_given_out_anew_and_there_are_so_many() {
    let mut j = Journal::in_memory().unwrap();
    let ids: Vec<SessionId> = (0..=MOST_PINNED).map(|_| SessionId::new()).collect();
    for s in &ids {
        j.create(s, "t", None, 10).unwrap();
    }
    j.arrange(&ids[..MOST_PINNED], &Arrange::Pin {}, 1).unwrap();
    let r = j.arrange(&ids[MOST_PINNED..], &Arrange::Pin {}, 1);
    assert!(matches!(r, Err(Error::Refused(_))), "{r:?}");
    // The second and the third change places for ever, each time between the same two.
    let mut want = ids[..MOST_PINNED].to_vec();
    for _ in 0..600 {
        let third = want.remove(2);
        want.insert(1, third.clone());
        j.arrange(&[third], &place(Some(&want[0])), 1).unwrap();
    }
    let mut all = j.sessions(100, 0).unwrap();
    all.retain(|s| s.arranged.pinned);
    all.sort_by(|x, y| x.arranged.place.cmp(&y.arranged.place));
    assert_eq!(all.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), want);
    assert!(all.iter().all(|s| s.arranged.place.as_ref().is_some_and(|p| p.len() <= 64)));
}

#[test]
fn what_is_old_is_at_rest_and_in_nobodys_hand() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j");
    let mut j = Journal::open(&p).unwrap();
    let a = AgentId("a".into());
    let s = |n: &str| SessionId(n.into());
    let names = [
        "old", "older", "new", "pinned", "away", "runs", "unseen", "owes", "says", "back", "named",
    ];
    for n in names {
        let at = if n == "new" {
            90
        } else if n == "older" {
            9
        } else {
            10
        };
        j.create(&s(n), "t", None, at).unwrap();
    }
    j.arrange(&[s("pinned")], &Arrange::Pin {}, 11).unwrap();
    j.aside_by(&[s("away")], "after 7 days", 11).unwrap();
    assert_eq!(arranged(&j, &s("away")).aside_why.as_deref(), Some("after 7 days"));
    let run = Body::RunStarted { run: RunId("r".into()), agent: a.clone(), why: None };
    j.append(&s("runs"), &[Event { seq: 2, at: 11, body: run }]).unwrap();
    j.put_unseen(&s("unseen"), &a, "failed", "x", 11).unwrap();
    j.put_owed(&s("owes"), &a, &RunId("r".into()), &a).unwrap();
    j.put_pending(&s("says"), &a, &ItemId("i".into()), "x").unwrap();
    // Its person has just had these in hand.
    j.aside_by(&[s("back")], "after 7 days", 11).unwrap();
    j.arrange(&[s("back")], &Arrange::Back {}, 80).unwrap();
    assert_eq!(arranged(&j, &s("back")), Arranged::default());
    let named = Body::SessionTitled { title: "n".into(), person: true };
    j.append(&s("named"), &[Event { seq: 2, at: 80, body: named }]).unwrap();
    let r = Reader::open(&p).unwrap();
    assert_eq!(r.old(50).unwrap(), [s("older"), s("old")]);
    assert_eq!(r.old(85).unwrap().len(), 4);
    assert!(r.old(5).unwrap().is_empty());
}
