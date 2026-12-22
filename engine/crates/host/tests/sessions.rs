//! How a person arranges their sessions, through the real host: named, pinned, set aside, snoozed and
//! put back, seen by every window, and what brings one back by itself. The agent is a program that
//! plays a script (`harness/tests/fake`).
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use axiom_host::{Config, client::Client};
use axiom_proto::*;
use serde_json::{Value, json};

use crate::common;
use common::*;

const FAKE: &str = env!("CARGO_BIN_EXE_host-fake-agent");
const HOUR: u64 = 3_600_000;

pub struct T {
    pub f: Fixture,
    pub c: Client,
    /// How far the host's clock is ahead of this machine's.
    ahead: Arc<AtomicU64>,
}
impl T {
    pub async fn new() -> Self {
        let f = fixture();
        for d in ["w", "home", "bin"] {
            std::fs::create_dir(f.dir.path().join(d)).unwrap();
        }
        std::fs::copy(FAKE, f.dir.path().join("bin/goose")).unwrap();
        let ahead = Arc::new(AtomicU64::new(0));
        f.serve_with(Self::config(&f, &ahead));
        let c = f.client().await;
        Self { f, c, ahead }
    }
    fn config(f: &Fixture, ahead: &Arc<AtomicU64>) -> Config {
        let mut c = Config::new(f.paths.clone());
        c.home = Some(f.dir.path().join("home"));
        c.programs = Some(vec![f.dir.path().join("bin")]);
        let ahead = ahead.clone();
        c.now = Arc::new(move || now_ms() + ahead.load(Relaxed));
        c.snooze_look = Duration::from_millis(20);
        c
    }
    pub async fn restart(&mut self) {
        self.c.call(Call::Shutdown { force: true }).await.unwrap();
        while self.f.paths.token().exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.serve().await;
    }
    pub async fn serve(&mut self) {
        self.f.serve_with(Self::config(&self.f, &self.ahead));
        self.c = self.f.client().await;
    }
    fn now(&self) -> u64 {
        now_ms() + self.ahead.load(Relaxed)
    }
    pub async fn session(&mut self, title: &str) -> SessionId {
        let w = self.f.dir.path().join("w").to_str().unwrap().to_owned();
        let call = Call::SessionCreate { title: title.into(), workspace: Some(w) };
        SessionId(self.c.call(call).await.unwrap()["session"].as_str().unwrap().into())
    }
    async fn all(&mut self) -> Vec<SessionInfo> {
        serde_json::from_value(self.c.call(Call::list()).await.unwrap()).unwrap()
    }
    async fn info(&mut self, s: &SessionId) -> SessionInfo {
        self.all().await.into_iter().find(|i| i.id == *s).unwrap()
    }
    async fn arrange(&mut self, s: &SessionId, act: Arrange) -> Vec<Before> {
        let v = self.c.call(arranges(s, act)).await.unwrap();
        serde_json::from_value(v).unwrap()
    }
    /// An agent that plays this.
    pub async fn agent(&mut self, s: &SessionId, script: &[Value]) -> AgentId {
        let text: String = script.iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(self.f.dir.path().join("bin/script.jsonl"), text).unwrap();
        let call = Call::AgentAdd {
            session: s.clone(),
            name: "Lead".into(),
            execution: Execution { harness: "goose".into(), ..Execution::default() },
            access: Access::Ask,
            trust: true,
            apart: false,
        };
        AgentId(self.c.call(call).await.unwrap()["agent"].as_str().unwrap().into())
    }
    pub async fn prompt(&mut self, s: &SessionId, a: &AgentId, text: &str) {
        let (session, agent) = (s.clone(), a.clone());
        self.c
            .call(Call::Prompt {
                session,
                agent,
                text: text.into(),
                key: None,
                when: None,
                with: Vec::new(),
            })
            .await
            .unwrap();
    }
    async fn waiting(&mut self) -> Vec<Waits> {
        serde_json::from_value(self.c.call(Call::Waiting {}).await.unwrap()).unwrap()
    }
    /// What waits, once there are so many.
    async fn waits(&mut self, n: usize) -> Vec<Waits> {
        for _ in 0..200 {
            let all = self.waiting().await;
            if all.len() == n {
                return all;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("not {n} of them: {:?}", self.waiting().await)
    }
    /// The question that is asked now is answered, and is no more.
    pub async fn answer(&mut self, answer: Answer) {
        let w = self.waits(1).await.remove(0);
        let request = w.request.unwrap();
        let digest = history(&self.f, &w.session)
            .into_iter()
            .find_map(|b| match b {
                Body::RequestOpened { request: r, digest, .. } if r == request => Some(digest),
                _ => None,
            })
            .unwrap();
        let call = Call::Answer {
            session: w.session,
            request: request.clone(),
            answer,
            digest,
            words: None,
        };
        self.c.call(call).await.unwrap();
        while self.waiting().await.iter().any(|w| w.request.as_ref() == Some(&request)) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    /// Until a session is no longer out of sight.
    async fn back(&mut self, s: &SessionId) {
        for _ in 0..200 {
            let a = self.info(s).await.arranged;
            if a.aside.is_none() && a.snoozed_at.is_none() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("it does not come back: {:?}", self.info(s).await);
    }
    async fn stays(&mut self, s: &SessionId) {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let a = self.info(s).await.arranged;
        assert!(a.aside.is_some() || a.snoozed_at.is_some(), "{a:?}");
    }
}

fn arranges(s: &SessionId, act: Arrange) -> Call {
    Call::SessionArrange { sessions: vec![s.clone()], act }
}
pub fn titles(s: &SessionId, title: &str) -> Call {
    Call::SessionTitle { session: s.clone(), title: title.into() }
}

pub fn acp(more: &[Value]) -> Vec<Value> {
    let mut all = vec![
        json!({"hear": {"method": "initialize"}}),
        json!({"say": {"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {}}}}),
        json!({"hear": {"method": "session/new"}}),
        json!({"say": {"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1"}}}),
    ];
    all.extend_from_slice(more);
    all
}
pub fn hear(text: &str) -> Value {
    json!({"hear": {"method": "session/prompt", "params": {"prompt": [{"type": "text", "text": text}]}}})
}
fn ask(id: u64) -> Value {
    json!({"say": {"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {"sessionId": "s1",
        "toolCall": {"toolCallId": "c", "title": "Run it", "rawInput": {"command": "make"}},
        "options": [{"optionId": "yes", "name": "Yes", "kind": "allow_once"},
            {"optionId": "no", "name": "No", "kind": "reject_once"}]}}})
}
fn answered(id: u64) -> Value {
    json!({"hear": {"id": id}})
}
pub fn end(id: u64) -> Value {
    json!({"say": {"jsonrpc": "2.0", "id": id, "result": {"stopReason": "end_turn"}}})
}
fn fails(id: u64) -> Value {
    json!({"say": {"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "no such key"}}})
}

/// The number that comes with the next word that the list is another.
async fn told(c: &mut Client) -> u64 {
    loop {
        let m = c.next_within(LONG).await.unwrap().expect("a word that the list is another");
        if let Message::Sessions { sessions } = m {
            return sessions;
        }
    }
}

#[tokio::test]
async fn a_session_is_named_and_every_window_is_told() {
    let mut t = T::new().await;
    let mut other = t.f.client().await;
    let s = t.session("fix the build please").await;
    let first = told(&mut other).await;
    let before = t.info(&s).await;
    other.call(Call::Follow { session: s.clone(), after: 1 }).await.unwrap();
    t.c.call(titles(&s, "  Fix the build ")).await.unwrap();
    assert!(told(&mut other).await > first);
    let now = t.info(&s).await;
    assert_eq!(now.title, "Fix the build");
    assert_eq!(now.arranged.titled_by.as_deref(), Some(PERSON));
    assert_eq!((now.updated, now.last_seq), (before.updated, 2), "it was not worked in");
    // Who has it open sees it in its history.
    let named = Body::SessionTitled { title: "Fix the build".into(), person: true };
    assert_eq!(history(&t.f, &s)[1], named);

    for no in ["two\nlines", "\u{7}", &"x".repeat(501)] {
        assert_eq!(refused(t.c.call(titles(&s, no)).await).code, ErrorCode::BadRequest, "{no:?}");
    }
    let nobody = SessionId("s_none".into());
    assert_eq!(refused(t.c.call(titles(&nobody, "x")).await).code, ErrorCode::NotFound);
    assert_eq!(refused(t.c.call(titles(&nobody, "")).await).code, ErrorCode::NotFound);
    // Without words it has the name again that it was made with, and is nobody's.
    t.c.call(titles(&s, " ")).await.unwrap();
    let now = t.info(&s).await;
    assert_eq!((now.title.as_str(), now.arranged.titled_by), ("fix the build please", None));
}

/// Told at once, and then not for each of many changes.
#[tokio::test]
async fn many_changes_are_few_words() {
    let mut t = T::new().await;
    let mut other = t.f.client().await;
    let s = t.session("a").await;
    told(&mut other).await;
    for i in 0..40 {
        let act = if i % 2 == 0 { Arrange::Pin {} } else { Arrange::Unpin {} };
        t.arrange(&s, act).await;
    }
    let (mut n, mut last) = (0, 0);
    while let Some(m) = other.next_within(Duration::from_millis(700)).await.unwrap() {
        if let Message::Sessions { sessions } = m {
            assert!(sessions > last);
            (n, last) = (n + 1, sessions);
        }
    }
    assert!((1..20).contains(&n), "{n} words for 40 changes");
    assert_eq!(last, 41, "the last word is of the last change");
}

/// Whoever only looks at the list has a word for the beginning of a run and for its end, and by each
/// the list is what it says.
#[tokio::test]
async fn a_run_is_told_when_it_begins_and_when_it_has_ended() {
    let mut t = T::new().await;
    let s = t.session("a").await;
    let a = t.agent(&s, &acp(&[hear("go"), json!({"sleep": 700}), end(2)])).await;
    let mut other = t.f.client().await;
    t.prompt(&s, &a, "go").await;
    for running in [true, false] {
        loop {
            told(&mut other).await;
            if t.info(&s).await.running == running {
                break;
            }
        }
        if running {
            t.answer(Answer::Once).await;
        }
    }
}

#[tokio::test]
async fn what_somebody_else_changed_since_is_not_put_back() {
    let mut t = T::new().await;
    let mut other = t.f.client().await;
    let (a, b) = (t.session("a").await, t.session("b").await);
    let both = |act| Call::SessionArrange { sessions: vec![a.clone(), b.clone()], act };
    let v = t.c.call(both(Arrange::Aside {})).await.unwrap();
    let before: Vec<Before> = serde_json::from_value(v).unwrap();
    // It is there still when the host is another.
    t.restart().await;
    assert!(t.info(&a).await.arranged.aside.is_some());
    let undo = |before| Call::SessionArrange { sessions: vec![], act: Arrange::Restore { before } };
    drop(other);
    other = t.f.client().await;
    other.call(arranges(&b, Arrange::Pin {})).await.unwrap();
    let e = refused(t.c.call(undo(before.clone())).await);
    assert!(e.message.contains("since"), "{e:?}");
    assert!(t.info(&a).await.arranged.aside.is_some(), "all or none");
    t.c.call(undo(before[..1].to_vec())).await.unwrap();
    assert_eq!(t.info(&a).await.arranged, Arranged::default());
    // Once.
    assert!(t.c.call(undo(before[..1].to_vec())).await.is_err());

    // What makes no sense is refused in words.
    for (sessions, act) in [
        (vec![], Arrange::Aside {}),
        (vec![a.clone(), a.clone()], Arrange::Aside {}),
        (vec![a.clone(); 101], Arrange::Pin {}),
        (vec![a.clone(), b.clone()], Arrange::Place { after: None }),
        (vec![a.clone()], Arrange::Place { after: None }),
        (vec![a.clone()], Arrange::Restore { before: before.clone() }),
        (vec![a.clone()], Arrange::Snooze { until: Some(1) }),
        (vec![SessionId("s_none".into())], Arrange::Pin {}),
    ] {
        let words = format!("{sessions:?} {act:?}");
        assert!(t.c.call(Call::SessionArrange { sessions, act }).await.is_err(), "{words}");
    }
}

/// Nothing at work and nothing that asks is hidden; a word in it brings a session back.
#[tokio::test]
async fn only_what_is_at_rest_is_set_aside() {
    let mut t = T::new().await;
    let s = t.session("a").await;
    let wait = json!({"sleep": 700});
    let a = t.agent(&s, &acp(&[hear("go"), wait, end(2), hear("more"), end(3)])).await;
    t.prompt(&s, &a, "go").await;
    // Whether it may be started.
    t.waits(1).await;
    let e = refused(t.c.call(arranges(&s, Arrange::Aside {})).await);
    assert!(e.code == ErrorCode::Busy && e.message.contains("asks"), "{e:?}");
    t.answer(Answer::Once).await;
    let e = refused(t.c.call(arranges(&s, Arrange::Aside {})).await);
    assert!(e.message.contains("at work"), "{e:?}");
    quiet(&mut t.c).await;
    t.arrange(&s, Arrange::Aside {}).await;
    t.stays(&s).await;
    t.prompt(&s, &a, "more").await;
    assert_eq!(t.info(&s).await.arranged.aside, None, "when the word is answered it is back");
}

#[tokio::test]
async fn a_snoozed_session_is_back_at_its_time() {
    let mut t = T::new().await;
    let (a, b, c) = (t.session("a").await, t.session("b").await, t.session("c").await);
    let now = t.now();
    t.arrange(&a, Arrange::Snooze { until: Some(now + HOUR) }).await;
    t.arrange(&b, Arrange::Snooze { until: Some(now + 3 * HOUR) }).await;
    t.arrange(&c, Arrange::Snooze { until: None }).await;
    t.stays(&a).await;
    // The clock goes on while the machine sleeps, and a timer does not.
    t.ahead.store(HOUR + 1000, Relaxed);
    t.back(&a).await;
    t.stays(&b).await;
    // Also when it passes while there is no host.
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    while t.f.paths.token().exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    t.ahead.store(4 * HOUR, Relaxed);
    t.f.serve_with(T::config(&t.f, &t.ahead));
    t.c = t.f.client().await;
    t.back(&b).await;
    t.stays(&c).await;
    let is = t.info(&c).await.arranged;
    assert_eq!(is.snoozed_until, None);
    t.arrange(&c, Arrange::Wake {}).await;
    t.back(&c).await;
}

/// What was asked before it was put off stays put off, and is still in what waits; what is asked
/// after, or fails, brings it back; what ends well does not.
#[tokio::test]
async fn a_new_question_or_a_failure_wakes_it() {
    let mut t = T::new().await;
    let s = t.session("a").await;
    let wait = json!({"sleep": 500});
    let script = [hear("go"), ask(5), answered(5), wait.clone(), ask(6), answered(6), wait];
    let more = [end(2), hear("fail"), json!({"sleep": 500}), fails(3)];
    let a = t.agent(&s, &acp(&[&script[..], &more].concat())).await;
    t.prompt(&s, &a, "go").await;
    t.answer(Answer::Once).await;
    let old = t.waits(1).await;
    assert!(!old[0].snoozed);
    t.arrange(&s, Arrange::Snooze { until: None }).await;
    t.stays(&s).await;
    let now = t.waiting().await;
    assert!(now[0].snoozed && now[0].request == old[0].request, "never lost: {now:?}");
    t.answer(Answer::Once).await;
    t.back(&s).await;
    assert!(!t.waits(1).await[0].snoozed, "it is another question");
    t.arrange(&s, Arrange::Snooze { until: None }).await;
    t.answer(Answer::Once).await;
    // It ends well, and is there when it is woken.
    let end = t.waits_for(Need::Finished).await;
    assert!(end.snoozed);
    t.stays(&s).await;
    t.prompt(&s, &a, "fail").await;
    assert_eq!(t.info(&s).await.arranged.snoozed_at, None, "a person's word");
    t.arrange(&s, Arrange::Snooze { until: None }).await;
    t.waits_for(Need::Failed).await;
    t.back(&s).await;
}

/// A person is told of a failure a little after it. That is no new one to who has put it off since.
#[tokio::test]
async fn what_had_failed_before_it_was_put_off_does_not_wake_it() {
    let mut t = T::new().await;
    let s = t.session("a").await;
    let a = t.agent(&s, &acp(&[hear("go"), fails(2)])).await;
    t.prompt(&s, &a, "go").await;
    t.answer(Answer::Once).await;
    quiet(&mut t.c).await;
    t.arrange(&s, Arrange::Snooze { until: None }).await;
    let w = t.waits_for(Need::Failed).await;
    assert!(w.snoozed && w.at <= t.info(&s).await.arranged.snoozed_at.unwrap_or(0), "{w:?}");
    t.stays(&s).await;
}

/// Off until it is said. What is old is set aside with why, but not what is at work, failed and was
/// not seen, or is pinned; and what its person brings back stays back.
#[tokio::test]
async fn sessions_are_set_aside_by_a_rule() {
    let mut t = T::new().await;
    let (old, pinned) = (t.session("old").await, t.session("pinned").await);
    let copy = t.session("copy").await;
    t.arrange(&pinned, Arrange::Pin {}).await;
    assert_eq!(t.c.call(Call::SessionRule {}).await.unwrap(), json!({}));
    t.ahead.store(8 * 24 * HOUR, Relaxed);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(t.info(&old).await.arranged.aside, None, "nobody has asked for it");
    for days in [0, 366] {
        assert!(t.c.call(Call::SessionRuleSet { days: Some(days) }).await.is_err());
    }
    // An agent of it has worked in a copy of the folder.
    let a = t.agent(&copy, &[]).await;
    let db = rusqlite::Connection::open(t.f.paths.journal()).unwrap();
    let made = "update agent set setup=json_set(setup, '$.apart', json('{\"folder\":\"/x\",\"made\":true}'))
        where id=?";
    assert_eq!(db.execute(made, [&a.0]).unwrap(), 1);
    t.c.call(Call::SessionRuleSet { days: Some(7) }).await.unwrap();
    for _ in 0..200 {
        if t.info(&old).await.arranged.aside.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let is = t.info(&old).await.arranged;
    assert_eq!(is.aside_why.as_deref(), Some("after 7 days"));
    assert_eq!(t.info(&pinned).await.arranged.aside, None);
    assert_eq!(t.info(&copy).await.arranged.aside, None);
    t.arrange(&old, Arrange::Back {}).await;
    // It is kept, and another host looks at once.
    t.restart().await;
    assert_eq!(t.c.call(Call::SessionRule {}).await.unwrap(), json!({"days": 7}));
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(t.info(&old).await.arranged.aside, None, "its person has had it in hand");
    // After as long again it is old again, within the hour.
    t.ahead.store(16 * 24 * HOUR, Relaxed);
    for _ in 0..200 {
        if t.info(&old).await.arranged.aside.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(t.info(&old).await.arranged.aside.is_some());
    t.c.call(Call::SessionRuleSet { days: None }).await.unwrap();
    assert_eq!(t.c.call(Call::SessionRule {}).await.unwrap(), json!({}));
}

/// What its person has seen waits for them again, since when it ended, until they see it again or it
/// is at work.
#[tokio::test]
async fn what_was_seen_can_be_not_seen() {
    let mut t = T::new().await;
    let s = t.session("a").await;
    let unseen = |agent| Call::Unseen { session: s.clone(), agent };
    let e = refused(t.c.call(unseen(None)).await);
    assert!(e.message.contains("nothing has come to an end"), "{e:?}");
    let script = [hear("go"), end(2), hear("more"), json!({"sleep": 600}), end(3)];
    let a = t.agent(&s, &acp(&script)).await;
    t.prompt(&s, &a, "go").await;
    t.answer(Answer::Once).await;
    let first = t.waits_for(Need::Finished).await;
    let seen = Call::Seen { session: s.clone(), agent: a.clone() };
    t.c.call(seen.clone()).await.unwrap();
    assert!(t.waiting().await.is_empty());
    t.c.call(unseen(None)).await.unwrap();
    let again = t.waits(1).await.remove(0);
    assert_eq!((again.need, &again.agent, &again.subject), (first.need, &a, &first.subject));
    assert!(again.at <= first.at && first.at - again.at < 10_000, "{again:?} {first:?}");
    // It is kept, and is old to a session that was put off after it.
    t.restart().await;
    assert_eq!(t.waits(1).await[0].at, again.at);
    t.arrange(&s, Arrange::Snooze { until: None }).await;
    t.c.call(unseen(Some(a.clone()))).await.unwrap();
    t.stays(&s).await;
    t.c.call(seen).await.unwrap();
    let nobody = Some(AgentId("a_none".into()));
    assert!(t.c.call(unseen(nobody)).await.is_err());
}

impl T {
    async fn waits_for(&mut self, need: Need) -> Waits {
        for _ in 0..200 {
            if let Some(w) = self.waiting().await.into_iter().find(|w| w.need == need) {
                return w;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no {need:?}: {:?}", self.waiting().await)
    }
}
