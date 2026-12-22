//! What was used and what it cost, added up.
// A test's helpers fail the test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use axiom_journal::{Journal, Reader};
use axiom_proto::*;
use proptest::prelude::*;

const DAY: u64 = 86_400_000;
/// Noon of 2026-12-22, UTC.
const NOON: u64 = 1_797_940_800_000;

struct J {
    dir: tempfile::TempDir,
    j: Journal,
    s: SessionId,
    seq: u64,
    at: u64,
}

fn agent() -> AgentId {
    AgentId("a".into())
}
fn on(harness: &str, connection: Option<&str>, model: &str, lane: Lane) -> UsedOn {
    UsedOn {
        harness: harness.into(),
        lane,
        connection: connection.map(Into::into),
        model: Some(model.into()),
        ..UsedOn::default()
    }
}
fn took(input: u64, output: u64) -> Usage {
    Usage { input: Some(input), output: Some(output), ..Usage::default() }
}
fn usd(amount: f64, of: Covers) -> Cost {
    Cost { amount, currency: "USD".into(), provenance: Provenance::Estimated, of }
}
fn total(model: Option<&str>, usage: Usage, cost: Option<f64>) -> ModelTotal {
    let cost = cost.map(|c| usd(c, Covers::Session));
    ModelTotal { model: model.map(Into::into), usage, cost }
}
fn said(on: UsedOn, of: Covers, usage: Usage, cost: Option<Cost>, totals: Vec<ModelTotal>) -> Body {
    Body::Usage {
        agent: agent(),
        usage,
        provenance: Provenance::Reported,
        of,
        run: Some(RunId("r".into())),
        on: Some(Box::new(on)),
        cost: cost.map(Box::new),
        totals,
        cut: false,
        aside: false,
    }
}
fn run(r: &str) -> Body {
    Body::RunStarted { run: RunId(r.into()), agent: agent(), why: None }
}
fn ended(r: &str) -> Body {
    Body::RunEnded { run: RunId(r.into()), outcome: Outcome::Completed, error: None, limit: None }
}

impl J {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut j = Journal::open(&dir.path().join("j")).unwrap();
        let s = SessionId("s".into());
        j.create(&s, "First", None, NOON).unwrap();
        Self { dir, j, s, seq: 1, at: NOON }
    }
    fn path(&self) -> std::path::PathBuf {
        self.dir.path().join("j")
    }
    fn say(&mut self, body: Body) {
        self.seq += 1;
        self.j.append(&self.s, &[Event { seq: self.seq, at: self.at, body }]).unwrap();
    }
    fn by(&self, by: UsageBy) -> UsageSum {
        by_of(&self.path(), by)
    }
}
fn by_of(p: &Path, by: UsageBy) -> UsageSum {
    Reader::open(p).unwrap().used(0, u64::MAX, by, 0).unwrap()
}

/// `modelUsage` has the sub-agents, and `usage` the main loop only: it is not added on top. Totals
/// do not add up, but what they have risen by does, also after the program began anew.
#[test]
fn a_running_total_counts_by_what_it_has_risen() {
    let mut t = J::new();
    t.say(run("r"));
    let claude = || on("claude", None, "opus", Lane::Program);
    for (opus, haiku, cost) in [(100, 10, 1.0), (150, 10, 1.5), (30, 5, 0.25)] {
        let totals = vec![
            total(Some("opus"), took(opus, 1), Some(cost)),
            total(Some("haiku"), took(haiku, 1), Some(0.0)),
        ];
        t.say(said(claude(), Covers::Turn, took(7, 7), Some(usd(cost, Covers::Session)), totals));
    }
    t.say(ended("r"));
    let m = t.by(UsageBy::Model);
    let of = |k: &str| m.rows.iter().find(|r| r.key.as_deref() == Some(k)).unwrap();
    assert_eq!((of("opus").input, of("opus").output), (Some(180), Some(2)));
    assert_eq!((of("haiku").input, of("haiku").output), (Some(15), Some(2)));
    assert_eq!(of("haiku").costs[0].amount, 0.0, "that it cost nothing was said");
    assert_eq!(m.all.input, Some(195));
    let want = UsageCost {
        amount: 1.75,
        currency: "USD".into(),
        lane: Lane::Program,
        provenance: Provenance::Estimated,
    };
    assert_eq!(m.all.costs, [want]);
    assert_eq!((m.all.runs, m.all.untold, m.all.unpriced), (1, 0, 0));
    assert_eq!(m.all.provenance, Some(Provenance::Reported));
}

/// Codex says a total without a model or a cost, and counts what came from its cache among what it
/// read. What its `last` is of is not documented.
#[test]
fn what_came_from_the_cache_is_counted_once() {
    let mut t = J::new();
    t.say(run("r"));
    let codex = || on("codex", Some("c_1"), "gpt", Lane::Program);
    let u = |i, c, o| Usage { cache_read: Some(c), ..took(i, o) };
    t.say(said(codex(), Covers::Unknown, u(9, 9, 9), None, vec![total(None, u(100, 80, 5), None)]));
    t.say(said(
        codex(),
        Covers::Unknown,
        u(9, 9, 9),
        None,
        vec![total(None, u(160, 120, 9), None)],
    ));
    t.say(ended("r"));
    let a = t.by(UsageBy::Account);
    assert_eq!(a.rows.len(), 1);
    let r = &a.rows[0];
    assert_eq!((r.key.as_deref(), r.harness.as_deref()), (Some("c_1"), Some("codex")));
    assert_eq!(
        (r.input, r.cache_read, r.output, r.reasoning),
        (Some(40), Some(120), Some(9), None)
    );
    assert_eq!((r.runs, r.untold, r.unpriced), (1, 0, 1));
}

/// A program that says a cost and no tokens (ACP): the tokens are unknown and not nothing.
#[test]
fn unknown_is_unknown_and_currencies_are_kept_apart() {
    let mut t = J::new();
    let acp = || on("acp", None, "m", Lane::Program);
    let euro = |amount| Cost { currency: "EUR".into(), ..usd(amount, Covers::Session) };
    for (r, amount) in [("r", 1.0), ("r", 1.0), ("r", 3.0)] {
        t.say(run(r));
        t.say(said(acp(), Covers::Unknown, Usage::default(), Some(euro(amount)), vec![]));
    }
    t.say(ended("r"));
    let key = on("pi", Some("k"), "m", Lane::Key);
    t.say(said(key, Covers::Answer, took(5, 5), Some(usd(2.0, Covers::Answer)), vec![]));
    // One that said nothing, and one that is on: more may be said of it.
    t.say(run("quiet"));
    t.say(ended("quiet"));
    t.say(run("on"));
    let a = t.by(UsageBy::Account);
    let of = |k: &str| a.rows.iter().find(|r| r.harness.as_deref() == Some(k)).unwrap();
    assert_eq!((of("acp").input, of("acp").output, of("acp").provenance), (None, None, None));
    assert_eq!(of("acp").costs.len(), 1);
    assert_eq!((of("acp").costs[0].amount, &*of("acp").costs[0].currency), (3.0, "EUR"));
    assert_eq!(a.all.costs.len(), 2);
    let paid: Vec<_> = a.all.costs.iter().filter(|c| c.lane == Lane::Key).collect();
    assert_eq!((paid.len(), paid[0].amount), (1, 2.0));
    assert_eq!((a.all.runs, a.all.unpriced), (2, 1));
}

#[test]
fn a_day_is_its_persons_day() {
    let mut t = J::new();
    let key = || on("pi", Some("k"), "m", Lane::Key);
    for (at, n) in [(NOON, 1), (NOON + DAY / 2 - 1, 2), (NOON + DAY / 2, 4)] {
        t.at = at;
        t.say(said(key(), Covers::Answer, took(n, 0), None, vec![]));
    }
    let r = Reader::open(&t.path()).unwrap();
    let days = |offset| {
        let s = r.used(0, u64::MAX, UsageBy::Day, offset).unwrap();
        s.rows.into_iter().map(|r| (r.key.unwrap(), r.input.unwrap())).collect::<Vec<_>>()
    };
    assert_eq!(days(0), [("2026-12-22".into(), 3), ("2026-12-23".into(), 4)]);
    assert_eq!(days(60), [("2026-12-22".into(), 1), ("2026-12-23".into(), 6)]);
    assert_eq!(days(-60), [("2026-12-22".into(), 7)]);
    let part = r.used(NOON + 1, NOON + DAY / 2, UsageBy::Day, i32::MIN).unwrap();
    assert_eq!(part.all.input, Some(2));
}

/// D-2 asks that what was said goes. How much was used says nothing of that.
#[test]
fn the_figures_outlive_the_session() {
    let mut t = J::new();
    let key = || on("pi", Some("k"), "m", Lane::Key);
    t.say(said(key(), Covers::Answer, took(5, 5), None, vec![]));
    let s = t.by(UsageBy::Session);
    assert_eq!((s.rows[0].key.as_deref(), s.rows[0].name.as_deref()), (Some("s"), Some("First")));
    // As a person deletes it (decision 0036).
    t.j.erase(&t.s, "First", NOON).unwrap();
    let s = t.by(UsageBy::Session);
    assert_eq!((s.rows.len(), &s.rows[0].key, &s.rows[0].name), (1, &None, &None));
    assert_eq!(s.all.input, Some(5));
}

/// What was used before it was brought in is in the first total, and was not used here.
#[test]
fn a_session_that_was_brought_in_counts_from_here_on() {
    let mut t = J::new();
    t.say(Body::SessionBrought(Box::new(BroughtIn {
        agent: agent(),
        program: "claude".into(),
        id: "x".into(),
        at: NOON,
        until: 4,
        left: LeftOut::default(),
    })));
    t.say(run("then"));
    t.say(ended("then"));
    t.say(run("r"));
    let claude = || on("claude", None, "opus", Lane::Program);
    for (n, cost) in [(1000, 9.0), (1010, 9.5)] {
        let totals = vec![total(Some("opus"), took(n, 0), Some(cost))];
        t.say(said(claude(), Covers::Turn, took(3, 0), Some(usd(cost, Covers::Session)), totals));
    }
    t.say(ended("r"));
    let all = t.by(UsageBy::Day).all;
    assert_eq!((all.input, all.costs[0].amount, all.runs), (Some(13), 0.5, 1));
}

/// On another account nothing is gone on with, and what is told there is all new, also if it is more.
#[test]
fn another_account_begins_anew() {
    let mut t = J::new();
    for (account, n) in [("a", 100), ("b", 150), ("b", 160), ("a", 170)] {
        let on = on("claude", Some(account), "opus", Lane::Program);
        let totals = vec![total(Some("opus"), took(n, 0), None)];
        t.say(said(on, Covers::Turn, took(1, 0), None, totals));
    }
    let a = t.by(UsageBy::Account);
    let of = |k: &str| a.rows.iter().find(|r| r.key.as_deref() == Some(k)).unwrap().input;
    assert_eq!((of("a"), of("b")), (Some(270), Some(160)));
}

/// The figures of before are not worth more than what was said.
#[test]
fn a_damaged_journal_of_before_still_opens() {
    let mut t = J::new();
    for i in 0..300 {
        let mark = format!("zz-{i}-{}", "x".repeat(400));
        t.say(Body::SessionTitled { title: mark, person: false });
    }
    let J { dir, j, s, .. } = t;
    let p = dir.path().join("j");
    drop(j);
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute_batch(
        "drop table usage; drop table usage_run; drop table usage_total;
         drop table usage_brought; drop table said; drop table said_fts;
             drop table said_left; drop table gone; pragma user_version=6;",
    )
    .unwrap();
    drop(c);
    let mut all = std::fs::read(&p).unwrap();
    let at = all.windows(7).position(|w| w == b"zz-150-").unwrap() / 4096 * 4096;
    all[at..at + 64].fill(0xEE);
    std::fs::write(&p, all).unwrap();
    let j = Journal::open(&p).unwrap();
    assert!(j.session(&s).unwrap().is_some());
    assert!(j.read(&s, 0, 1000).is_ok(), "what is whole can be read");
    assert!(Reader::open(&p).unwrap().check().is_err());
    assert_eq!(by_of(&p, UsageBy::Day), UsageSum::default());
}

/// What a program says is not believed without end: no sum runs over.
#[test]
fn absurd_figures_break_nothing() {
    let mut t = J::new();
    let key = || on("pi", Some("k"), "m", Lane::Key);
    for i in 0..40 {
        let cost = Cost { currency: format!("C{i}"), ..usd(1e308, Covers::Answer) };
        t.say(said(key(), Covers::Answer, took(u64::MAX, u64::MAX), Some(cost), vec![]));
        t.say(said(key(), Covers::Answer, took(1, 1), Some(usd(-1.0, Covers::Answer)), vec![]));
    }
    let s = t.by(UsageBy::Model);
    assert!(s.all.input.unwrap() > 1 << 40);
    assert_eq!(s.all.costs.len(), USAGE_COSTS);
    assert!(s.all.costs.iter().all(|c| c.amount.is_finite()));
}

/// 0, 1 or 2 models rise by so much, or the program begins anew.
fn steps() -> impl Strategy<Value = Vec<(bool, usize, u64, u64)>> {
    proptest::collection::vec((any::<bool>(), 0..3usize, 1..1000u64, 0..1000u64), 1..40)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    #[test]
    fn the_sum_is_the_sum_of_the_parts(steps in steps()) {
        let mut t = J::new();
        let (mut now, mut want) = ([(0, 0); 3], [(0, 0); 3]);
        for (anew, m, i, o) in steps {
            // One that begins anew with more than it had cannot be told from one that went on.
            if anew && i < now[m].0 {
                now[m] = (0, 0);
            }
            now[m] = (now[m].0 + i, now[m].1 + o);
            want[m] = (want[m].0 + i, want[m].1 + o);
            let names = ["a", "b", "c"];
            let told = names.iter().zip(now).filter(|(_, n)| n.0 > 0);
            let totals = told.map(|(k, n)| total(Some(k), took(n.0, n.1), Some(n.0 as f64)));
            let on = on("claude", None, "a", Lane::Program);
            t.say(said(on, Covers::Turn, took(1, 1), None, totals.collect()));
        }
        let s = t.by(UsageBy::Model);
        for (k, w) in ["a", "b", "c"].iter().zip(want) {
            let r = s.rows.iter().find(|r| r.key.as_deref() == Some(*k));
            prop_assert_eq!(r.map_or(0, |r| r.input.unwrap()), w.0);
            prop_assert_eq!(r.map_or(0, |r| r.output.unwrap()), w.1);
            prop_assert_eq!(r.map_or(0.0, |r| r.costs[0].amount), w.0 as f64);
        }
        // One of before is brought forward to the same.
        let all = [UsageBy::Day, UsageBy::Model, UsageBy::Account, UsageBy::Session];
        let had: Vec<_> = all.iter().map(|b| t.by(*b)).collect();
        let c = rusqlite::Connection::open(t.path()).unwrap();
        c.execute_batch(
            "drop table usage; drop table usage_run; drop table usage_total;
             drop table usage_brought; drop table said; drop table said_fts;
             drop table said_left; drop table gone; pragma user_version=6;",
        ).unwrap();
        drop(c);
        let J { dir, j, .. } = t;
        drop(j);
        let p = dir.path().join("j");
        drop(Journal::open(&p).unwrap());
        let have: Vec<_> = all.iter().map(|b| by_of(&p, *b)).collect();
        prop_assert_eq!(have, had);
    }
}

/// Printed, not judged: how long it takes depends on who else is at work here. What is judged is
/// that it is found by its index.
#[test]
fn a_hundred_thousand_are_added_up() {
    let t = J::new();
    let c = rusqlite::Connection::open(t.path()).unwrap();
    c.execute_batch(&format!(
        "with recursive n(n) as (select 0 union all select n+1 from n where n<99999)
         insert into usage(session, agent, at, harness, lane, connection, model, input, output,
           provenance, cost, currency, cost_provenance)
         select 's', 'a', {NOON} + n * 60000, 'pi', 'key', 'c' || (n % 3), 'm' || (n % 9), n, 1, 0,
           0.5, 'USD', 'reported' from n;"
    ))
    .unwrap();
    for by in [UsageBy::Day, UsageBy::Model, UsageBy::Account, UsageBy::Session] {
        let begun = std::time::Instant::now();
        let s = t.by(by);
        println!("{by:?}: {:?}", begun.elapsed());
        assert_eq!((s.all.output, s.all.costs[0].amount), (Some(100_000), 50_000.0));
    }
    let plan: String = c
        .query_row(
            "explain query plan select sum(input) from usage where at>=? and at<?",
            [NOON as i64, i64::MAX],
            |r| r.get(3),
        )
        .unwrap();
    assert!(plan.contains("usage_at"), "{plan}");
}
