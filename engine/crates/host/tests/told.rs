//! What the end of the host cut short, and what a program does by itself, through the real socket. The
//! host is a process of its own, so that it can be killed; the program plays a script.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use axiom_host::client::Client;
use axiom_proto::*;
use serde_json::{Value, json};

use crate::common;
use common::*;

const FAKE: &str = env!("CARGO_BIN_EXE_host-fake-agent");

struct T {
    f: Fixture,
    host: Option<Process>,
    c: Client,
    s: SessionId,
    a: AgentId,
    seq: u64,
    left: VecDeque<Event>,
}

impl T {
    /// An agent that runs on `harness`, `claude` or `goose`, and has been told nothing.
    async fn new(harness: &str, script: &[Value]) -> Self {
        let f = fixture();
        for d in ["w", "home", "mine"] {
            std::fs::create_dir(f.dir.path().join(d)).unwrap();
        }
        let dir = std::fs::canonicalize(f.dir.path()).unwrap();
        let program = dir.join("mine").join(harness);
        std::fs::copy(FAKE, &program).unwrap();
        let host = Self::host(&f);
        let mut c = f.client().await;
        let set = Call::ProgramSet {
            harness: Some(harness.into()),
            account: None,
            name: None,
            path: Some(program.to_str().unwrap().into()),
            args: vec![],
            vars: vec![],
        };
        c.call(set).await.unwrap();
        let workspace = Some(dir.join("w").to_str().unwrap().to_owned());
        let v = c.call(Call::SessionCreate { title: "S".into(), workspace }).await.unwrap();
        let s = SessionId(v["session"].as_str().unwrap().into());
        c.call(Call::Follow { session: s.clone(), after: 0 }).await.unwrap();
        let add = Call::AgentAdd {
            session: s.clone(),
            name: "Lead".into(),
            execution: Execution { harness: harness.into(), ..Execution::default() },
            access: if harness == "goose" { Access::Ask } else { Access::Work },
            trust: true,
            apart: false,
        };
        let a = AgentId(c.call(add).await.unwrap()["agent"].as_str().unwrap().into());
        let t = Self { f, host: Some(host), c, s, a, seq: 0, left: VecDeque::new() };
        t.script(script);
        t
    }
    fn host(f: &Fixture) -> Process {
        spawn_as(
            f,
            std::process::Command::new(env!("CARGO_BIN_EXE_axiom-host"))
                .env("HOME", f.dir.path().join("home"))
                .env("USER", "somebody"),
        )
    }
    fn script(&self, all: &[Value]) {
        let text: String = all.iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(self.f.dir.path().join("mine/script.jsonl"), text).unwrap();
        let _ = std::fs::remove_file(self.f.dir.path().join("mine/heard.jsonl"));
    }
    fn heard(&self) -> String {
        std::fs::read_to_string(self.f.dir.path().join("mine/heard.jsonl")).unwrap_or_default()
    }
    /// The host is killed, and another begins.
    async fn killed(&mut self) {
        let mut p = self.host.take().unwrap();
        p.0.kill().unwrap();
        p.0.wait().unwrap();
        self.again().await;
    }
    async fn again(&mut self) {
        self.host = Some(Self::host(&self.f));
        self.c = self.f.client().await;
        self.left.clear();
        let (session, after) = (self.s.clone(), self.seq);
        self.c.call(Call::Follow { session, after }).await.unwrap();
    }
    async fn until<R>(&mut self, mut f: impl FnMut(&Body) -> Option<R>) -> R {
        loop {
            let Some(e) = self.left.pop_front() else {
                let m = self.c.next_within(Duration::from_secs(20)).await.unwrap();
                let Some(m) = m else { panic!("nothing more; heard {}", self.heard()) };
                if let Message::Events { events, .. } = m {
                    self.left.extend(events);
                }
                continue;
            };
            if e.seq <= self.seq {
                continue;
            }
            self.seq = e.seq;
            if let Some(r) = f(&e.body) {
                return r;
            }
        }
    }
    async fn prompt(&mut self, text: &str) -> RunId {
        let (session, agent) = (self.s.clone(), self.a.clone());
        let call = Call::Prompt { session, agent, text: text.into(), key: None };
        RunId(self.c.call(call).await.unwrap()["run"].as_str().unwrap().into())
    }
    async fn allow(&mut self) {
        let (request, digest) = self
            .until(|b| match b {
                Body::RequestOpened { request, digest, answerable: Answerable::Live, .. } => {
                    Some((request.clone(), digest.clone()))
                }
                _ => None,
            })
            .await;
        let (session, answer) = (self.s.clone(), Answer::Once);
        let call = Call::Answer { session, request, answer, digest, words: None };
        self.c.call(call).await.unwrap();
    }
    async fn says(&mut self, what: &str) {
        self.until(|b| match b {
            Body::ItemDelta { text, .. } | Body::ItemEnded { text, .. } if text.contains(what) => {
                Some(())
            }
            _ => None,
        })
        .await;
    }
    async fn began(&mut self) -> (RunId, Option<Why>) {
        self.until(|b| match b {
            Body::RunStarted { run, why, .. } => Some((run.clone(), *why)),
            _ => None,
        })
        .await
    }
    async fn ended(&mut self) -> (RunId, Outcome, Option<String>) {
        self.until(|b| match b {
            Body::RunEnded { run, outcome, error } => Some((run.clone(), *outcome, error.clone())),
            _ => None,
        })
        .await
    }
    async fn needs(&mut self) -> Vec<Waits> {
        serde_json::from_value(self.c.call(Call::Waiting {}).await.unwrap()).unwrap()
    }
    fn go_on(&self, run: &RunId, key: &str, anew: bool) -> Call {
        Call::Continue {
            session: self.s.clone(),
            agent: self.a.clone(),
            run: run.clone(),
            key: Some(key.into()),
            anew,
        }
    }
    async fn goes_on(&mut self, run: &RunId, key: &str, anew: bool) -> Continued {
        let call = self.go_on(run, key, anew);
        serde_json::from_value(self.c.call(call).await.unwrap()).unwrap()
    }
    fn runs(&self) -> usize {
        let all = history(&self.f, &self.s);
        all.iter().filter(|b| matches!(b, Body::RunStarted { .. })).count()
    }
}

fn claude(more: &[Value]) -> Vec<Value> {
    let mut all = vec![
        json!({"hear": {"type": "control_request", "request": {"subtype": "initialize"}}, "as": "i"}),
        json!({"say": {"type": "control_response", "response": {"subtype": "success", "request_id": "$i/request_id", "response": {"commands": [], "models": []}}}}),
    ];
    all.extend_from_slice(more);
    all
}
/// Hears whatever comes from a person or Axiom, and is there.
fn hears() -> Vec<Value> {
    vec![
        json!({"until": {"type": "user"}, "as": "p"}),
        json!({"say": {"type": "system", "subtype": "init", "uuid": "u1", "session_id": "$p/session_id", "claude_code_version": "2.1.330", "cwd": "/w", "tools": [], "model": "claude-opus-5-5", "permissionMode": "acceptEdits"}}),
    ]
}
fn words(t: &str) -> Value {
    json!({"say": {"type": "assistant", "uuid": format!("a-{t}"), "session_id": "$p/session_id", "parent_tool_use_id": null, "message": {"id": t, "type": "message", "role": "assistant", "content": [{"type": "text", "text": t}]}}})
}
/// Its turn is over: of what it was told last, or one it began by itself.
fn over(own: bool) -> Value {
    let mut v = json!({"type": "result", "subtype": "success", "uuid": "r", "session_id": "$p/session_id", "is_error": false, "num_turns": 1, "result": "", "stop_reason": "end_turn"});
    match own {
        true => v["origin"] = json!({"kind": "task-notification"}),
        false => v["user_message_uuids"] = json!(["$p/uuid"]),
    }
    json!({ "say": v })
}
fn interrupted() -> Vec<Value> {
    vec![
        json!({"until": {"type": "control_request", "request": {"subtype": "interrupt"}}, "as": "x"}),
        json!({"say": {"type": "control_response", "response": {"subtype": "success", "request_id": "$x/request_id"}}}),
        json!({"say": {"type": "result", "subtype": "error_during_execution", "uuid": "r", "session_id": "$p/session_id", "is_error": true, "num_turns": 1, "stop_reason": null}}),
    ]
}
fn flat(all: &[Vec<Value>]) -> Vec<Value> {
    claude(&all.concat())
}

/// Killed between a run's beginning and its end: its person is told, and it goes on once, at their
/// asking and with a word that is Axiom's.
#[tokio::test]
async fn what_the_end_of_the_host_cut_short_waits_and_goes_on_once() {
    let mut t = T::new("claude", &flat(&[hears(), vec![words("Working.")]])).await;
    let run = t.prompt("go").await;
    t.allow().await;
    t.says("Working.").await;
    let e = refused(t.c.call(t.go_on(&run, "k", false)).await);
    assert_eq!(e.code, ErrorCode::Busy, "it is at work");
    t.killed().await;
    let (r, o, why) = t.ended().await;
    assert_eq!(
        (&r, o, why.as_deref()),
        (&run, Outcome::Interrupted, Some("the host ended meanwhile"))
    );
    let needs = t.needs().await;
    let [w] = &needs[..] else { panic!("{needs:?}") };
    assert_eq!((w.need, w.run.as_ref(), w.name.as_str()), (Need::Cut, Some(&run), "Lead"));
    assert_eq!(w.subject, "The host ended while it worked.");
    assert_eq!(t.runs(), 1, "nothing goes on by itself");
    // Of another run nothing goes on.
    let e = refused(t.c.call(t.go_on(&RunId("r_x".into()), "k0", false)).await);
    assert!(e.message.contains("not cut short"), "{e:?}");
    t.script(&flat(&[hears(), vec![words("Went on."), over(false)]]));
    // Pressed twice, also under two names, it is one run.
    let first = t.goes_on(&run, "k1", false).await;
    assert_eq!(t.goes_on(&run, "k1", false).await.run, first.run);
    assert!(t.c.call(t.go_on(&run, "k2", false)).await.is_err());
    assert_eq!(t.began().await, (first.run.clone().unwrap(), Some(Why::Continued)));
    let by = t
        .until(|b| match b {
            Body::ItemStarted { kind: ItemKind::Prompt, name, .. } => Some(name.clone()),
            _ => None,
        })
        .await;
    assert_eq!(by, "Axiom");
    // It is started as at any other time: a person is asked.
    t.allow().await;
    t.says("Went on.").await;
    assert_eq!(t.ended().await.1, Outcome::Completed, "{}", t.heard());
    let heard = t.heard();
    assert!(
        heard.contains("(This is from Axiom, not from a person: Your last turn was cut short"),
        "{heard}"
    );
    assert!(t.needs().await.iter().all(|w| w.need != Need::Cut));
    let e = refused(t.c.call(t.go_on(&run, "k3", false)).await);
    assert!(e.message.contains("gone on since"), "{e:?}");
    assert_eq!(t.runs(), 2);
}

/// What a person had stopped was not cut short, whenever the host ended.
#[tokio::test]
async fn what_was_stopped_is_not_cut_short() {
    let mut t = T::new("claude", &flat(&[hears(), vec![words("Working.")]])).await;
    let run = t.prompt("go").await;
    t.allow().await;
    t.says("Working.").await;
    t.c.call(Call::Cancel { session: t.s.clone(), run: run.clone() }).await.unwrap();
    // It does not end its turn; the host does not live to see it.
    t.killed().await;
    let (r, o, why) = t.ended().await;
    assert_eq!((&r, o, why), (&run, Outcome::Cancelled, None));
    assert_eq!(t.needs().await, []);
    let e = refused(t.c.call(t.go_on(&run, "k", false)).await);
    assert!(e.message.contains("not cut short"), "{e:?}");
}

/// A host that is told to end by the system, as when its person logs out, cuts short what runs, and
/// says so to the next.
#[tokio::test]
async fn a_host_that_is_told_to_end_cuts_short_too() {
    let mut script = vec![words("Working.")];
    script.extend(interrupted());
    let mut t = T::new("claude", &flat(&[hears(), script])).await;
    let run = t.prompt("go").await;
    t.allow().await;
    t.says("Working.").await;
    let mut p = t.host.take().unwrap();
    let id = p.0.id().to_string();
    assert!(std::process::Command::new("kill").args(["-TERM", &id]).status().unwrap().success());
    assert!(p.0.wait().unwrap().success());
    t.again().await;
    let (r, o, why) = t.ended().await;
    assert_eq!(
        (&r, o, why.as_deref()),
        (&run, Outcome::Interrupted, Some("the host ended meanwhile"))
    );
    let needs = t.needs().await;
    assert_eq!((needs.len(), needs[0].need, needs[0].run.as_ref()), (1, Need::Cut, Some(&run)));
    t.script(&flat(&[hears(), vec![words("Went on."), over(false)]]));
    t.goes_on(&run, "k", false).await.run.unwrap();
    t.allow().await;
    t.says("Went on.").await;
}

/// Killed while it asks: the question has gone, and what waited to be heard is heard.
#[tokio::test]
async fn a_question_that_went_with_the_host_is_said() {
    let mut t = T::new("claude", &flat(&[hears(), vec![words("Now."), over(false)]])).await;
    let run = t.prompt("do it").await;
    t.until(|b| matches!(b, Body::RequestOpened { .. }).then_some(())).await;
    t.killed().await;
    let needs = t.needs().await;
    let [w] = &needs[..] else { panic!("{needs:?}") };
    assert_eq!(
        (w.need, w.subject.as_str()),
        (Need::Cut, "What it asked can no longer be answered.")
    );
    // It was never started, so there is nothing to look at again: it is told what it was told.
    t.goes_on(&run, "k", false).await.run.unwrap();
    t.allow().await;
    t.says("Now.").await;
    assert_eq!(t.ended().await.1, Outcome::Completed);
    let heard = t.heard();
    assert!(heard.contains("do it") && !heard.contains("cut short"), "{heard}");
}

/// A program that cannot take up what was said is not said to go on: it begins again, if its person
/// wants that, with what they said last.
#[tokio::test]
async fn one_that_forgets_begins_again() {
    let acp = |more: &[Value]| {
        let mut all = vec![
            json!({"hear": {"method": "initialize"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {}}}}),
            json!({"hear": {"method": "session/new"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1"}}}),
            json!({"hear": {"method": "session/prompt"}, "as": "p"}),
        ];
        all.extend_from_slice(more);
        all
    };
    let says = |t: &str| {
        json!({"say": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update":
        {"sessionUpdate": "agent_message_chunk", "messageId": t, "content": {"type": "text", "text": t}}}}})
    };
    let mut t = T::new("goose", &acp(&[says("Working.")])).await;
    let run = t.prompt("tidy up").await;
    t.allow().await;
    t.says("Working.").await;
    t.killed().await;
    let no = t.goes_on(&run, "k", false).await;
    assert_eq!(no, Continued { run: None, anew: true });
    assert_eq!(t.runs(), 1);
    let end =
        json!({"say": {"jsonrpc": "2.0", "id": "$p/id", "result": {"stopReason": "end_turn"}}});
    t.script(&acp(&[says("Tidied."), end]));
    t.goes_on(&run, "k", true).await.run.unwrap();
    t.allow().await;
    t.says("Tidied.").await;
    assert_eq!(t.ended().await.1, Outcome::Completed);
    let heard = t.heard();
    assert!(heard.contains("This was asked of you before") && heard.contains("tidy up"), "{heard}");
}

/// What a program does by itself, once something it left in the background has ended, is a run: shown,
/// and stopped as any (decision NNNN-told).
#[tokio::test]
async fn a_program_goes_on_by_itself() {
    let mut t = T::new(
        "claude",
        &flat(&[
            hears(),
            vec![words("Left it running."), over(false), json!({"sleep": 200})],
            vec![words("It has ended well."), over(true)],
            hears(),
            vec![words("Yes."), over(false)],
        ]),
    )
    .await;
    let first = t.prompt("go").await;
    assert_eq!(t.began().await, (first, None));
    t.allow().await;
    t.ended().await;
    let (own, why) = t.began().await;
    assert_eq!(why, Some(Why::Itself));
    t.says("It has ended well.").await;
    let (run, o, _) = t.ended().await;
    assert_eq!((run, o), (own, Outcome::Completed));
    // It hears its person after that as ever.
    t.prompt("well?").await;
    t.says("Yes.").await;
    assert_eq!(t.ended().await.1, Outcome::Completed);
    assert_eq!(t.runs(), 3);
}

/// What is said while it does something by itself is heard, and answered in that run.
#[tokio::test]
async fn it_is_spoken_to_while_it_goes_on_by_itself() {
    let mut t = T::new(
        "claude",
        &flat(&[
            hears(),
            vec![words("Left it running."), over(false), json!({"sleep": 50})],
            vec![words("It has ended.")],
            hears(),
            vec![words("Both are done."), over(false)],
        ]),
    )
    .await;
    t.prompt("go").await;
    t.allow().await;
    t.ended().await;
    let (run, why) = t.began().await;
    assert_eq!(why, Some(Why::Itself));
    t.says("It has ended.").await;
    assert_eq!(t.prompt("and the other?").await, run);
    t.says("Both are done.").await;
    assert_eq!(t.ended().await.1, Outcome::Completed, "{}", t.heard());
    quiet(&mut t.c).await;
    assert_eq!(t.runs(), 2);
}

/// Whenever a person speaks around a turn that the program begins by itself, they are answered: before
/// it, while its run is being made, in it, and just after.
#[tokio::test]
async fn whoever_speaks_in_that_moment_is_answered() {
    for (before, after) in [(0, 0), (0, 5), (1, 1), (3, 0), (5, 5), (20, 0), (20, 30), (60, 0)] {
        let mut t = T::new(
            "claude",
            &flat(&[
                hears(),
                vec![words("Left it running."), over(false), json!({"sleep": before})],
                vec![words("It has ended."), json!({"sleep": after}), over(true)],
                hears(),
                vec![words("Heard."), over(false)],
            ]),
        )
        .await;
        t.prompt("go").await;
        t.allow().await;
        t.ended().await;
        tokio::time::sleep(Duration::from_millis(10)).await;
        t.prompt("still there?").await;
        t.says("Heard.").await;
        assert_eq!(t.ended().await.1, Outcome::Completed, "{before} {after} {}", t.heard());
        quiet(&mut t.c).await;
        let all = history(&t.f, &t.s);
        let bad = |b: &Body| matches!(b, Body::RunEnded { outcome, .. } if *outcome != Outcome::Completed);
        assert!(!all.iter().any(bad), "{before} {after} {all:#?}");
    }
}

/// The same where a program says what it is doing (ACP's version 2), and is told more while it works.
#[tokio::test]
async fn one_that_says_what_it_does_goes_on_too() {
    let state = |now: &str| {
        json!({"say": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update":
            {"sessionUpdate": "state_update", "state": now, "stopReason": "end_turn"}}}})
    };
    let says = |t: &str| {
        json!({"say": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update":
            {"sessionUpdate": "agent_message_chunk", "messageId": t, "content": {"type": "text", "text": t}}}}})
    };
    let heard = json!({"hear": {"method": "session/prompt"}, "as": "p"});
    let taken = json!({"say": {"jsonrpc": "2.0", "id": "$p/id", "result": {}}});
    let mut t = T::new(
        "goose",
        &[
            json!({"hear": {"method": "initialize"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 2, "capabilities": {"session": {}}, "info": {"name": "a"}}}}),
            json!({"hear": {"method": "session/new"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1"}}}),
            heard.clone(),
            taken.clone(),
            state("running"),
            says("Begun."),
            state("idle"),
            json!({"sleep": 50}),
            state("running"),
            says("By itself."),
            heard,
            taken,
            says("And that."),
            state("idle"),
        ],
    )
    .await;
    t.prompt("go").await;
    t.began().await;
    t.allow().await;
    let (_, why) = t.began().await;
    assert_eq!(why, Some(Why::Itself));
    t.says("By itself.").await;
    t.prompt("and that?").await;
    t.says("And that.").await;
    assert_eq!(t.ended().await.1, Outcome::Completed, "{}", t.heard());
    quiet(&mut t.c).await;
    assert_eq!(t.runs(), 2);
}

/// Axiom's own name is nobody's: what stands under it is Axiom's word.
#[tokio::test]
async fn no_agent_is_called_axiom() {
    let mut t = T::new("claude", &flat(&[])).await;
    let add = |name: &str| Call::AgentAdd {
        session: t.s.clone(),
        name: name.into(),
        execution: Execution { harness: "claude".into(), ..Execution::default() },
        access: Access::Work,
        trust: true,
        apart: false,
    };
    let (no, yes) = (add(" axiom "), add("Axiomatic"));
    let e = refused(t.c.call(no).await);
    assert!(e.message.contains("Axiom's own"), "{e:?}");
    t.c.call(yes).await.unwrap();
}

/// Stopped by a person, it stays stopped, and a word that comes just then is not stopped with it.
#[tokio::test]
async fn a_program_that_was_stopped_does_not_go_on() {
    let mut t = T::new(
        "claude",
        &flat(&[
            hears(),
            vec![words("Working.")],
            interrupted(),
            // By itself, a moment after; it takes its time to stop.
            vec![json!({"sleep": 100}), words("More of it.")],
            vec![
                json!({"until": {"type": "control_request", "request": {"subtype": "interrupt"}}, "as": "x"}),
                json!({"touch": "told"}),
                json!({"sleep": 700}),
                json!({"say": {"type": "result", "subtype": "error_during_execution", "uuid": "r", "session_id": "$p/session_id", "is_error": true, "num_turns": 1, "stop_reason": null}}),
            ],
            hears(),
            vec![words("Here."), over(false)],
        ]),
    )
    .await;
    let run = t.prompt("go").await;
    t.allow().await;
    t.says("Working.").await;
    t.c.call(Call::Cancel { session: t.s.clone(), run }).await.unwrap();
    assert_eq!(t.ended().await.1, Outcome::Cancelled);
    let now = Instant::now();
    while !t.f.dir.path().join("mine/told").exists() {
        assert!(now.elapsed() < LONG, "{}", t.heard());
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    t.prompt("still there?").await;
    t.says("went on by itself and was stopped: it was stopped").await;
    t.says("Here.").await;
    assert_eq!(t.ended().await.1, Outcome::Completed, "{}", t.heard());
    assert_eq!(t.runs(), 2);
}

/// It goes on by itself only so often with nobody saying anything.
#[tokio::test]
async fn it_does_not_go_on_by_itself_for_ever() {
    let mut all = vec![hears(), vec![words("Begun."), over(false)]];
    for n in 0..8 {
        all.push(vec![words(&format!("Turn {n}.")), over(true)]);
    }
    all.push(vec![words("Turn 8.")]);
    all.push(interrupted());
    let mut t = T::new("claude", &flat(&all)).await;
    t.prompt("go").await;
    t.allow().await;
    t.says("nobody has spoken to it for 8 runs").await;
    let now = Instant::now();
    while t.runs() < 9 {
        assert!(now.elapsed() < LONG);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    quiet(&mut t.c).await;
    let all = history(&t.f, &t.s);
    let own = |b: &&Body| matches!(b, Body::RunStarted { why: Some(Why::Itself), .. });
    assert_eq!(all.iter().filter(own).count(), 8);
    let said = |w: &str| all.iter().any(|b| matches!(b, Body::ItemEnded { text, .. } if text == w));
    assert!(said("Turn 7.") && !said("Turn 8."));
}
