//! Schedules (decision 0027) through the real host, with a clock of the test's. The program plays a
//! script (`harness/tests/fake`): no real harness is run.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use axiom_host::{Clock, Config, client::Client};
use axiom_proto::*;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use crate::common::*;

/// 22 December 2026, 08:00 in UTC, a Tuesday.
const EIGHT: u64 = 1_797_926_400_000;
const HOUR: u64 = 3_600_000;

struct Hands(AtomicU64);
impl Clock for Hands {
    fn now(&self) -> u64 {
        self.0.load(Relaxed)
    }
    fn zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

struct T {
    f: Fixture,
    clock: Arc<Hands>,
    c: Client,
}

impl T {
    async fn new() -> Self {
        let f = fixture();
        for d in ["w", "home", "bin"] {
            std::fs::create_dir(f.dir.path().join(d)).unwrap();
        }
        let fake = env!("CARGO_BIN_EXE_host-fake-agent");
        std::fs::copy(fake, f.dir.path().join("bin/goose")).unwrap();
        let clock = Arc::new(Hands(AtomicU64::new(EIGHT)));
        f.serve_with(Self::config(&f, &clock));
        let c = f.client().await;
        Self { f, clock, c }
    }
    fn config(f: &Fixture, clock: &Arc<Hands>) -> Config {
        let mut c = Config::new(f.paths.clone());
        c.home = Some(f.dir.path().join("home"));
        c.programs = Some(vec![f.dir.path().join("bin")]);
        c.clock = clock.clone();
        c.clock_every = Duration::from_millis(20);
        c
    }
    async fn again(&mut self) {
        self.c.call(Call::Shutdown { force: true }).await.unwrap();
        self.gone().await;
        self.f.serve_with(Self::config(&self.f, &self.clock));
        self.c = self.f.client().await;
    }
    async fn gone(&self) {
        let until = std::time::Instant::now() + LONG;
        while self.f.paths.token().exists() {
            assert!(std::time::Instant::now() < until, "the host is there still");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    fn at(&self, hours: f64) {
        self.clock.0.store(EIGHT + (hours * HOUR as f64) as u64, Relaxed);
    }
    fn at_w(&self) -> String {
        std::fs::canonicalize(self.f.dir.path().join("w")).unwrap().to_str().unwrap().into()
    }
    /// What the program hears, and does then: one prompt, and it is done.
    fn script(&self, hears: &str, more: &[Value]) {
        let mut all = vec![
            json!({"hear": {"method": "initialize"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {}}}}),
            json!({"hear": {"method": "session/new"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1"}}}),
            json!({"hear": {"method": "session/prompt", "params": {"prompt": [{"type": "text", "text": hears}]}}}),
        ];
        all.extend_from_slice(more);
        let text: String = all.iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(self.f.dir.path().join("bin/script.jsonl"), text).unwrap();
        let _ = std::fs::remove_file(self.f.dir.path().join("bin/heard.jsonl"));
    }
    fn what(&self, when: When) -> Schedule {
        Schedule {
            name: "Morning review".into(),
            workspace: self.f.dir.path().join("w").to_str().unwrap().into(),
            execution: Execution { harness: "goose".into(), ..Execution::default() },
            access: Access::Ask,
            trust: true,
            apart: false,
            text: "look at it".into(),
            when,
        }
    }
    fn set(&self, when: When) -> Call {
        Call::ScheduleSet { id: None, what: self.what(when), on: true }
    }
    async fn info(&mut self, call: Call) -> ScheduleInfo {
        serde_json::from_value(self.c.call(call).await.unwrap()).unwrap()
    }
    async fn list(&mut self) -> Vec<ScheduleInfo> {
        serde_json::from_value(self.c.call(Call::Schedules {}).await.unwrap()).unwrap()
    }
    /// Its last turn, once it is so.
    async fn turned(&mut self, f: impl Fn(&Turn) -> bool) -> Turn {
        let until = std::time::Instant::now() + LONG;
        loop {
            let all = self.list().await;
            if let Some(t) = all[0].past.first().filter(|t| f(t)) {
                return t.clone();
            }
            assert!(std::time::Instant::now() < until, "{all:#?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    async fn sessions(&mut self) -> Vec<Value> {
        self.c.call(Call::list()).await.unwrap().as_array().unwrap().clone()
    }
    /// The question that is open in a session, with its digest.
    async fn question(&mut self, s: &SessionId) -> (RequestId, String, String) {
        self.c.call(Call::Follow { session: s.clone(), after: 0 }).await.unwrap();
        loop {
            let m = self.c.next_within(LONG).await.unwrap().expect("a question");
            let Message::Events { events, .. } = m else { continue };
            for e in events {
                if let Body::RequestOpened { request, digest, what, .. } = e.body {
                    return (request, digest, what);
                }
            }
        }
    }
    async fn answer(&mut self, s: &SessionId, a: Answer) -> String {
        let (request, digest, what) = self.question(s).await;
        let session = s.clone();
        let call = Call::Answer { session, request, answer: a, digest, words: None };
        self.c.call(call).await.unwrap();
        what
    }
}

fn end() -> Vec<Value> {
    vec![json!({"say": {"jsonrpc": "2.0", "id": 2, "result": {"stopReason": "end_turn"}}})]
}
fn nine() -> When {
    When::Daily { minute: 9 * 60, days: vec![] }
}

#[tokio::test]
async fn it_begins_a_session_that_asks_first() {
    let mut t = T::new().await;
    t.script("look at it", &end());
    let k = t.info(t.set(nine())).await;
    assert_eq!((k.on, k.next), (true, Some(EIGHT + HOUR)));
    // As an agent there would be: the folder by its real name.
    assert_eq!(k.what.workspace, t.at_w());
    t.at(0.9);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(t.sessions().await.is_empty());
    t.at(1.01);
    let turn = t.turned(|t| t.session.is_some()).await;
    assert_eq!((turn.at, turn.came, turn.outcome), (EIGHT + HOUR, Came::Started, None));
    let s = turn.session.unwrap();
    let all = t.sessions().await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["title"], "Morning review, 22 Dec 09:00");
    assert_eq!(all[0]["workspace"], t.at_w().as_str());
    // Nothing has run: its program's start waits for a person, as any does.
    let what = t.answer(&s, Answer::Once).await;
    assert!(what.contains("asks to start"), "{what}");
    let turn = t.turned(|t| t.outcome.is_some()).await;
    assert_eq!((turn.outcome, turn.words), (Some(Outcome::Completed), None));
    // On record, before its program was started.
    let of = Call::Audit { after: 0, limit: 10, session: Some(s), before: None };
    let log: Vec<axiom_policy::audit::Entry> =
        serde_json::from_value(t.c.call(of).await.unwrap()).unwrap();
    let tools: Vec<_> = log.iter().map(|e| e.tool.as_str()).collect();
    assert_eq!(tools, ["harness/goose", "schedule"]);
    assert!(
        log[1].subject.contains("Morning review") && log[1].subject.contains("2026-12-22 09:00")
    );
    // The same day again: nothing.
    t.at(2.0);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!((t.sessions().await.len(), t.list().await[0].next), (1, Some(EIGHT + 25 * HOUR)));
}

#[tokio::test]
async fn one_that_waits_for_its_person_is_not_begun_beside_itself() {
    let mut t = T::new().await;
    t.script("look at it", &end());
    let k = t.info(t.set(When::Every { minutes: 60 })).await;
    t.at(1.0);
    let s = t.turned(|t| t.session.is_some()).await.session.unwrap();
    t.at(3.5);
    let turn = t.turned(|t| t.came == Came::Skipped).await;
    assert_eq!((turn.at, turn.before), (EIGHT + 3 * HOUR, 1));
    let e = refused(t.c.call(Call::ScheduleRun { id: k.id.clone() }).await);
    assert_eq!(e.code, ErrorCode::Busy);
    assert_eq!(t.sessions().await.len(), 1);
    // A no is an end like another.
    t.answer(&s, Answer::Deny).await;
    let until = std::time::Instant::now() + LONG;
    while t.list().await[0].past[1].outcome != Some(Outcome::Failed) {
        assert!(std::time::Instant::now() < until);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // By hand, while it is off: its session is said at once.
    t.info(Call::ScheduleTurn { id: k.id.clone(), on: false }).await;
    let v = t.c.call(Call::ScheduleRun { id: k.id.clone() }).await.unwrap();
    let turn = t.turned(|t| t.came == Came::Started).await;
    assert_eq!(turn.session.unwrap().0, v["session"].as_str().unwrap());
    assert_eq!((t.sessions().await.len(), t.list().await[0].on), (2, false));
    t.c.call(Call::ScheduleRemove { id: k.id }).await.unwrap();
    assert!(t.list().await.is_empty());
    assert_eq!(t.sessions().await.len(), 2, "what it began stays");
}

#[tokio::test]
async fn what_came_while_the_host_was_away() {
    let mut t = T::new().await;
    t.script("look at it", &end());
    t.info(t.set(nine())).await;
    t.at(1.0);
    t.turned(|t| t.session.is_some()).await;
    // Cut short with its host, and not begun again by the next.
    t.again().await;
    let turn = t.turned(|t| t.outcome.is_some()).await;
    assert_eq!(turn.outcome, Some(Outcome::Interrupted));
    assert_eq!(t.sessions().await.len(), 1);
    // Three days: the last of them, once.
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    t.gone().await;
    t.at(3.0 * 24.0 + 3.0);
    t.f.serve_with(T::config(&t.f, &t.clock));
    t.c = t.f.client().await;
    let turn = t.turned(|t| t.before == 2 && t.session.is_some()).await;
    assert_eq!((turn.at, turn.began), (EIGHT + 73 * HOUR, EIGHT + 75 * HOUR));
    assert_eq!(t.sessions().await.len(), 2);
    // Too late in the day: it is said, and nothing begins.
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    t.gone().await;
    t.at(4.0 * 24.0 + 8.0);
    t.f.serve_with(T::config(&t.f, &t.clock));
    t.c = t.f.client().await;
    t.turned(|t| t.came == Came::Missed).await;
    assert_eq!(t.sessions().await.len(), 2);
}

#[tokio::test]
async fn another_folder_at_its_path_stops_it() {
    let mut t = T::new().await;
    t.info(t.set(nine())).await;
    let w = t.f.dir.path().join("w");
    // Made while the first is there: the system cannot give it the first one's number.
    std::fs::create_dir(t.f.dir.path().join("other")).unwrap();
    std::fs::remove_dir(&w).unwrap();
    std::fs::rename(t.f.dir.path().join("other"), &w).unwrap();
    t.at(1.0);
    let turn = t.turned(|t| t.came == Came::Refused).await;
    assert!(turn.words.unwrap().contains("Another folder"));
    let k = t.list().await.remove(0);
    assert!(!k.on && k.stopped.is_some());
    assert!(t.sessions().await.is_empty(), "there is not even a session");
    let turn = Call::ScheduleTurn { id: k.id.clone(), on: true };
    assert!(refused(t.c.call(turn).await).message.contains("Another folder"));
    // Its person says which it is.
    let what = t.what(nine());
    let k = t.info(Call::ScheduleSet { id: Some(k.id), what, on: true }).await;
    assert!(k.on && k.stopped.is_none());
}

#[tokio::test]
async fn it_is_checked_as_an_agent_is() {
    let mut t = T::new().await;
    // The folder's own settings for it take effect only where its person says so (SI-5).
    let what = Schedule { trust: false, ..t.what(nine()) };
    let e = refused(t.c.call(Call::ScheduleSet { id: None, what, on: true }).await);
    assert!(e.message.contains("say that they may take effect"), "{e}");
    for x in [
        Execution { harness: "axiom".into(), ..Execution::default() },
        Execution { harness: "nobody".into(), ..Execution::default() },
        Execution {
            connection: Some("c_none".into()),
            model: Some("m".into()),
            ..Execution::default()
        },
    ] {
        let what = Schedule { execution: x, ..t.what(nine()) };
        refused(t.c.call(Call::ScheduleSet { id: None, what, on: true }).await);
    }
    let what = Schedule { workspace: "w".into(), ..t.what(nine()) };
    refused(t.c.call(Call::ScheduleSet { id: None, what, on: true }).await);
    // Axiom's own folder is nobody's to work in.
    let data = t.f.paths.data.to_str().unwrap().to_owned();
    let what = Schedule { workspace: data, ..t.what(nine()) };
    refused(t.c.call(Call::ScheduleSet { id: None, what, on: true }).await);
    assert!(t.list().await.is_empty());
    for call in [
        Call::ScheduleTurn { id: "k_none".into(), on: true },
        Call::ScheduleRun { id: "k_none".into() },
        Call::ScheduleRemove { id: "k_none".into() },
        Call::ScheduleSet { id: Some("k_none".into()), what: t.what(nine()), on: true },
    ] {
        assert_eq!(refused(t.c.call(call).await).code, ErrorCode::NotFound);
    }
    // Its program is gone when it comes: said, and off after three.
    let k = t.info(t.set(When::Every { minutes: 60 })).await;
    std::fs::remove_file(t.f.dir.path().join("bin/goose")).unwrap();
    for h in 1..=3u64 {
        t.at(h as f64);
        t.turned(|t| t.at == EIGHT + h * HOUR && t.came == Came::Refused).await;
    }
    let now = t.list().await.remove(0);
    assert_eq!((now.id, now.on), (k.id, false));
    assert_eq!(now.stopped.as_deref(), Some("It failed 3 times in a row."));
    assert!(t.sessions().await.is_empty());
}

/// What went wrong after there was a session of it leads there.
#[tokio::test]
async fn one_that_fails_late_says_where() {
    let mut t = T::new().await;
    let what = Schedule { apart: true, ..t.what(nine()) };
    let k = t.info(Call::ScheduleSet { id: None, what, on: true }).await;
    // No copy of its folder can be made.
    std::fs::write(t.f.paths.data.join("copies"), "").unwrap();
    t.at(1.0);
    let turn = t.turned(|t| t.came == Came::Refused).await;
    assert!(turn.words.is_some());
    let all = t.sessions().await;
    assert_eq!(all.len(), 1);
    assert_eq!(turn.session.expect("its session").0, all[0]["id"].as_str().unwrap());
    refused(t.c.call(Call::ScheduleRun { id: k.id }).await);
    assert!(t.list().await[0].past[0].session.is_some());
}

/// A host without a window stays while a schedule is on, and no longer.
#[tokio::test]
async fn the_host_stays_for_it() {
    let f = fixture();
    for d in ["w", "home", "bin"] {
        std::fs::create_dir(f.dir.path().join(d)).unwrap();
    }
    std::fs::copy(env!("CARGO_BIN_EXE_host-fake-agent"), f.dir.path().join("bin/goose")).unwrap();
    let clock = Arc::new(Hands(AtomicU64::new(EIGHT)));
    let mut cfg = T::config(&f, &clock);
    cfg.idle_exit = Some(Duration::from_millis(150));
    let host = f.serve_with(cfg);
    let mut t = T { c: f.client().await, f, clock };
    let k = t.info(t.set(nine())).await;
    let old = std::mem::replace(&mut t.c, t.f.client().await);
    drop(old);
    t.c.call(Call::Schedules {}).await.unwrap();
    // Nobody is there.
    let paths = t.f.paths.clone();
    let T { c, f, clock } = t;
    drop(c);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(!host.is_finished() && paths.token().exists());
    let mut t = T { c: f.client().await, f, clock };
    t.info(Call::ScheduleTurn { id: k.id, on: false }).await;
    drop(t.c);
    tokio::time::timeout(LONG, host).await.expect("it ends").unwrap().unwrap();
}
