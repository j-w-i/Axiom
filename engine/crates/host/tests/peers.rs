//! Agents of one session that give each other work. Every agent is a program that plays a script
//! (`harness/tests/fake`), and gives work with Axiom's `agent` tool through the host's MCP server, as a
//! harness does: no real harness is run.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{path::PathBuf, sync::Arc, time::Duration};

use axiom_host::{Config, Host, HostError, client::Client, connections::MemoryVault};
use axiom_proto::*;
use serde_json::{Value, json};

use crate::common;
use common::*;

pub(crate) const FAKE: &str = env!("CARGO_BIN_EXE_host-fake-agent");

pub(crate) struct T {
    pub(crate) f: Fixture,
    pub(crate) c: Client,
    pub(crate) s: SessionId,
    pub(crate) log: Vec<Body>,
    /// Whatever a person is asked, they allow, once; but what is asked of as this, they deny.
    pub(crate) yes: bool,
    pub(crate) no: Option<&'static str>,
    pub(crate) programs: usize,
    /// Ends the host as the system does.
    pub(crate) stop: Option<tokio::sync::oneshot::Sender<()>>,
}

/// An agent, and the folder of its program: what it plays, what it heard, what it used.
pub(crate) struct A {
    pub(crate) id: AgentId,
    pub(crate) dir: PathBuf,
}

impl T {
    pub(crate) fn config(f: &Fixture) -> Config {
        let mut c = Config::new(f.paths.clone());
        c.home = Some(f.dir.path().join("home"));
        c.vault = Arc::new(MemoryVault::default());
        c.programs = Some(vec![f.dir.path().join("bin")]);
        c.bridge = Some(env!("CARGO_BIN_EXE_axiom-host").into());
        // Where a test wants an agent not to wait long for its person.
        if let Ok(ms) = std::fs::read_to_string(f.dir.path().join("patience")) {
            c.patience = Duration::from_millis(ms.parse().unwrap());
        }
        // Or a host not to stay long with nobody there.
        if let Ok(ms) = std::fs::read_to_string(f.dir.path().join("idle")) {
            c.idle_exit = Some(Duration::from_millis(ms.parse().unwrap()));
        }
        c
    }
    pub(crate) async fn new() -> Self {
        let f = fixture();
        for d in ["w", "home", "bin"] {
            std::fs::create_dir(f.dir.path().join(d)).unwrap();
        }
        f.serve_with(Self::config(&f));
        let mut c = f.client().await;
        let w = f.dir.path().join("w").to_str().unwrap().to_owned();
        let call = Call::SessionCreate { title: "S".into(), workspace: Some(w) };
        let v = c.call(call).await.unwrap();
        let s = SessionId(v["session"].as_str().unwrap().into());
        c.call(Call::Follow { session: s.clone(), after: 0 }).await.unwrap();
        Self { f, c, s, log: vec![], yes: true, no: None, programs: 0, stop: None }
    }
    /// An agent whose program, one of the person's own (0016), plays `script` the first time it is
    /// started. It asks before each change: that is all such a program may.
    /// A program of the person's own that plays `script`, and the harness it is known as.
    pub(crate) async fn program(&mut self, script: &[Value]) -> (String, A) {
        self.programs += 1;
        let dir = self.f.dir.path().join(format!("program{}", self.programs));
        std::fs::create_dir(&dir).unwrap();
        // By its long name, on a system where folders have two.
        let dir = std::fs::canonicalize(dir).unwrap();
        std::fs::copy(FAKE, dir.join("agent")).unwrap();
        let a = A { id: AgentId(String::new()), dir };
        self.then(&a, script);
        let call = Call::ProgramSet {
            harness: None,
            account: None,
            name: Some(format!("Program {}", self.programs)),
            path: Some(a.dir.join("agent").to_str().unwrap().to_owned()),
            args: vec![],
            vars: vec![],
        };
        let harness = self.c.call(call).await.unwrap()["harness"].as_str().unwrap().to_owned();
        (harness, a)
    }
    pub(crate) async fn agent(&mut self, name: &str, script: &[Value]) -> A {
        let (harness, a) = self.program(script).await;
        let execution = Execution { harness, ..Execution::default() };
        let call = Call::AgentAdd {
            session: self.s.clone(),
            name: name.into(),
            execution,
            access: Access::Ask,
            trust: true,
            apart: false,
        };
        let v = self.c.call(call).await.unwrap();
        A { id: AgentId(v["agent"].as_str().unwrap().into()), ..a }
    }
    /// What its program plays the next time it is started; what it heard and used before is kept.
    pub(crate) fn then(&self, a: &A, script: &[Value]) {
        let text: String = script.iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(a.dir.join("script.jsonl"), text).unwrap();
    }
    pub(crate) async fn prompt(&mut self, a: &A, text: &str) -> RunId {
        let (session, agent) = (self.s.clone(), a.id.clone());
        let call = Call::Prompt {
            session,
            agent,
            text: text.into(),
            key: None,
            when: None,
            with: Vec::new(),
        };
        RunId(self.c.call(call).await.unwrap()["run"].as_str().unwrap().into())
    }
    pub(crate) async fn take(&mut self, b: Body) {
        if let Body::RequestOpened { request, digest, what, .. } = &b
            && self.yes
        {
            let answer = if self.no == Some(what.as_str()) { Answer::Deny } else { Answer::Once };
            self.answer(request.clone(), answer, digest.clone()).await;
        }
        self.log.push(b);
    }
    pub(crate) async fn until<R>(&mut self, mut f: impl FnMut(&Body) -> Option<R>) -> R {
        loop {
            let m = self.c.next_within(Duration::from_secs(30)).await.unwrap();
            let Some(m) = m else { panic!("nothing more after {:#?}", self.log) };
            if let Message::Events { events, .. } = m {
                let mut found = None;
                for e in events {
                    found = found.or_else(|| f(&e.body));
                    self.take(e.body).await;
                }
                if let Some(r) = found {
                    return r;
                }
            }
        }
    }
    pub(crate) async fn end_of(&mut self, run: &RunId) -> Outcome {
        for b in &self.log {
            if let Body::RunEnded { run: r, outcome, .. } = b
                && r == run
            {
                return *outcome;
            }
        }
        let run = run.clone();
        self.until(|b| match b {
            Body::RunEnded { run: r, outcome, .. } if *r == run => Some(*outcome),
            _ => None,
        })
        .await
    }
    /// The next run of an agent to end, after what has been seen.
    pub(crate) async fn next_end(&mut self, a: &A) -> Outcome {
        let mut mine: Option<RunId> = None;
        let id = a.id.clone();
        self.until(|b| match b {
            Body::RunStarted { run, agent, .. } if *agent == id => {
                mine = Some(run.clone());
                None
            }
            Body::RunEnded { run, outcome, .. } if Some(run) == mine.as_ref() => Some(*outcome),
            _ => None,
        })
        .await
    }
    pub(crate) async fn question(&mut self) -> (RequestId, String, String, String) {
        self.until(|b| match b {
            Body::RequestOpened { request, digest, subject, scope, .. } => {
                Some((request.clone(), digest.clone(), subject.clone(), scope.clone()))
            }
            _ => None,
        })
        .await
    }
    pub(crate) async fn answer(&mut self, request: RequestId, answer: Answer, digest: String) {
        let call = Call::Answer { session: self.s.clone(), request, answer, digest, words: None };
        self.c.call(call).await.unwrap();
    }
    /// What is said meanwhile, for a while.
    pub(crate) async fn hear_for(&mut self, d: Duration) {
        let until = tokio::time::Instant::now() + d;
        loop {
            let left = until.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                return;
            }
            if let Ok(Some(Message::Events { events, .. })) = self.c.next_within(left).await {
                for e in events {
                    self.take(e.body).await;
                }
            }
        }
    }
    /// Nothing more begins by itself. What a person is asked meanwhile is answered.
    pub(crate) async fn still(&mut self) {
        self.hear_for(Duration::from_millis(900)).await;
        let since = std::time::Instant::now();
        while self.c.call(Call::Status {}).await.unwrap()["runs"] != 0 {
            assert!(since.elapsed() < Duration::from_secs(60), "still at work: {:#?}", self.log);
            self.hear_for(Duration::from_millis(20)).await;
        }
        self.hear_for(Duration::from_millis(50)).await;
    }
    pub(crate) async fn restart(&mut self) {
        self.c.call(Call::Shutdown { force: true }).await.unwrap();
        self.again().await;
    }
    /// A host that the system can end.
    async fn restart_until(&mut self) {
        self.c.call(Call::Shutdown { force: true }).await.unwrap();
        while self.f.paths.token().exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let until = std::time::Instant::now() + LONG;
        let host = loop {
            match Host::start(Self::config(&self.f)) {
                Err(HostError::AlreadyRunning) if std::time::Instant::now() < until => {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                h => break h.unwrap(),
            }
        };
        tokio::spawn(host.serve_until(async {
            let _ = stopped.await;
        }));
        self.stop = Some(stop);
        self.c = self.f.client().await;
        self.c.call(Call::Follow { session: self.s.clone(), after: 0 }).await.unwrap();
    }
    /// After the host has gone.
    pub(crate) async fn again(&mut self) {
        while self.f.paths.token().exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.f.serve_with(Self::config(&self.f));
        self.c = self.f.client().await;
        let v = self.c.call(Call::SessionList { limit: 1, offset: 0 }).await.unwrap();
        let after = v[0]["last_seq"].as_u64().unwrap();
        self.c.call(Call::Follow { session: self.s.clone(), after }).await.unwrap();
    }
    /// Runs of an agent that have begun.
    pub(crate) fn runs(&self, a: &A) -> usize {
        let of = |b: &&Body| matches!(b, Body::RunStarted { agent, .. } if *agent == a.id);
        self.log.iter().filter(of).count()
    }
    pub(crate) fn audit_of(v: Value) -> Vec<axiom_policy::audit::Entry> {
        serde_json::from_value(v).unwrap()
    }
}

impl A {
    /// All its program was told, over all its starts.
    pub(crate) fn heard(&self) -> String {
        std::fs::read_to_string(self.dir.join("heard.jsonl")).unwrap_or_default()
    }
    /// How often its program was told `what`.
    pub(crate) fn told(&self, what: &str) -> usize {
        self.heard().matches(what).count()
    }
    /// What it was answered by Axiom's tool, in order.
    pub(crate) fn used(&self) -> Vec<(String, bool)> {
        let all = std::fs::read_to_string(self.dir.join("used.jsonl")).unwrap_or_default();
        let one = |l: &str| {
            let v: Value = serde_json::from_str(l).unwrap();
            (v["text"].as_str().unwrap().to_owned(), v["ok"] == true)
        };
        all.lines().map(one).collect()
    }
    /// What it was answered last.
    pub(crate) fn last(&self) -> String {
        self.used().pop().map(|u| u.0).unwrap_or_default()
    }
    pub(crate) fn started(&self) -> bool {
        self.dir.join("seen.json").exists()
    }
}

// What a program plays.

pub(crate) fn acp(more: &[Value]) -> Vec<Value> {
    let mut all = vec![
        json!({"hear": {"method": "initialize"}}),
        json!({"say": {"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {}}}}),
        json!({"hear": {"method": "session/new"}}),
        json!({"say": {"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1"}}}),
    ];
    all.extend_from_slice(more);
    all
}
/// Its next prompt, which says exactly `text`.
pub(crate) fn hear(text: &str) -> Value {
    json!({"hear": {"method": "session/prompt", "params": {"prompt": [{"type": "text", "text": text}]}}, "as": "p"})
}
/// Its next prompt, whatever it says.
pub(crate) fn prompted() -> Value {
    json!({"hear": {"method": "session/prompt"}, "as": "p"})
}
pub(crate) fn words(t: &str) -> Value {
    json!({"say": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update":
        {"sessionUpdate": "agent_message_chunk", "messageId": t, "content": {"type": "text", "text": t}}}}})
}
/// The end of the turn it was prompted to.
pub(crate) fn done() -> Value {
    json!({"say": {"jsonrpc": "2.0", "id": "$p/id", "result": {"stopReason": "end_turn"}}})
}
/// A turn: whatever it is told, it does `steps`.
pub(crate) fn turn(steps: &[Value]) -> Vec<Value> {
    let mut all = vec![prompted()];
    all.extend_from_slice(steps);
    all.push(done());
    all
}
/// It works until it is stopped, and then it is.
pub(crate) fn stopped() -> [Value; 2] {
    [
        json!({"until": {"method": "session/cancel"}}),
        json!({"say": {"jsonrpc": "2.0", "id": "$p/id", "result": {"stopReason": "cancelled"}}}),
    ]
}
/// It answers its prompt with an error.
pub(crate) fn fails(words: &str) -> Value {
    json!({"say": {"jsonrpc": "2.0", "id": "$p/id", "error": {"code": -32603, "message": words}}})
}
pub(crate) fn sleep(ms: u64) -> Value {
    json!({"sleep": ms})
}
/// Axiom's `agent` tool, through the server it was given.
pub(crate) fn uses(args: Value) -> Value {
    json!({"mcp": {"name": "agent", "arguments": args}})
}
pub(crate) fn tell(name: &str, text: &str) -> Value {
    uses(json!({"do": "tell", "name": name, "text": text}))
}
pub(crate) fn wait() -> Value {
    uses(json!({"do": "wait", "seconds": 20}))
}

/// The agents added to the session, by name: who started each, and whether it works apart.
pub(crate) fn added(log: &[Body]) -> Vec<(String, Option<AgentId>, Option<Access>, bool)> {
    let of = |b: &Body| match b {
        Body::AgentAdded { name, parent, access, apart, .. } => {
            Some((name.clone(), parent.clone(), *access, *apart))
        }
        _ => None,
    };
    log.iter().filter_map(of).collect()
}

/// An agent starts another, with a person's yes: on what it was told, apart if it changes files,
/// told who started it; what it comes to reaches the one that started it by itself.
#[tokio::test]
async fn one_starts_another_and_is_told_what_came_of_it() {
    let mut t = T::new().await;
    let (helper, h) = t.program(&acp(&turn(&[words("It says hello.")]))).await;
    let start =
        json!({"do": "start", "name": "Helper", "text": "Look at a.txt.", "harness": helper});
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("go"),
                uses(start),
                words("started"),
                done(),
                prompted(),
                words("All known."),
                done(),
            ]),
        )
        .await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let used = lead.used();
    assert!(used[0].1, "{used:?}");
    assert!(used[0].0.starts_with("Helper has it."), "{used:?}");
    // A person was asked, about exactly that.
    let asked = t.log.iter().find_map(|b| match b {
        Body::RequestOpened { what, subject, scope, .. } if what == "asks to start Helper" => {
            Some((subject.clone(), scope.clone()))
        }
        _ => None,
    });
    let (subject, scope) = asked.expect("a person is asked");
    assert_eq!(subject, "Helper: Look at a.txt.");
    assert!(scope.contains("asks before each change, in a copy of its own"), "{scope}");
    let started = added(&t.log);
    assert_eq!(started[1], ("Helper".into(), Some(lead.id.clone()), Some(Access::Ask), true));
    // What it came to reaches Lead by itself.
    assert_eq!(t.next_end(&lead).await, Outcome::Completed);
    assert_eq!(lead.told("It says hello."), 1);
    // It was told who started it, and what it is to do.
    let heard = h.heard();
    assert!(heard.contains("You are Helper, one of the agents of this session."), "{heard}");
    assert!(
        heard.contains("Lead started you for a task: what you say last is your report to it"),
        "{heard}"
    );
    assert!(heard.contains("Look at a.txt."), "{heard}");
}

/// Without a yes nothing is started; a name that is taken, or a harness there is not, is said so.
#[tokio::test]
async fn nothing_is_started_without_a_yes_or_with_a_wrong_name() {
    let mut t = T::new().await;
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("go"),
                uses(json!({"do": "start", "name": "Helper", "text": "x"})),
                uses(json!({"do": "start", "name": "Lead", "text": "x"})),
                uses(json!({"do": "start", "name": "Other", "text": "x", "harness": "nothing-like-it"})),
                done(),
            ]),
        )
        .await;
    t.no = Some("asks to start Helper");
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let used = lead.used();
    assert!(used.iter().all(|u| !u.1), "{used:?}");
    assert!(used[1].0.contains("there is an agent named Lead"), "{used:?}");
    assert!(used[2].0.contains("there is no harness nothing-like-it; there are: "), "{used:?}");
    assert_eq!(added(&t.log).len(), 1, "only Lead");
}

/// One that takes a word while it works: ACP's version 2.
fn acp2(more: &[Value]) -> Vec<Value> {
    let mut all = acp(more);
    let hello =
        json!({"protocolVersion": 2, "capabilities": {"session": {}}, "info": {"name": "a"}});
    all[1] = json!({"say": {"jsonrpc": "2.0", "id": 0, "result": hello}});
    all
}

impl T {
    /// Until `a` says something in the run it is in.
    pub(crate) async fn at_work(&mut self, a: &A) {
        let id = a.id.clone();
        self.until(|b| match b {
            Body::ItemStarted { agent, kind: ItemKind::Prose, .. } if *agent == id => Some(()),
            _ => None,
        })
        .await;
    }
}

/// What a program of ACP's version 2 says it is doing; at `idle`, its turn has ended.
fn state(now: &str) -> Value {
    json!({"say": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update":
        {"sessionUpdate": "state_update", "state": now, "stopReason": "end_turn"}}}})
}

const JOINED: &str =
    "(This is from Axiom, not from a person: Reviewer joined this session: it runs on ";

/// Who joins while it works is told it then, in the same run, as Axiom's and not a person's.
#[tokio::test]
async fn who_joins_while_it_works_is_told_it_then() {
    let mut t = T::new().await;
    let lead = t
        .agent(
            "Lead",
            &acp2(&[
                hear("go"),
                json!({"say": {"jsonrpc": "2.0", "id": "$p/id", "result": {}}}),
                state("running"),
                words("working"),
                json!({"hear": {"method": "session/prompt"}, "as": "q"}),
                json!({"say": {"jsonrpc": "2.0", "id": "$q/id", "result": {}}}),
                words("noted"),
                state("idle"),
            ]),
        )
        .await;
    let run = t.prompt(&lead, "go").await;
    t.at_work(&lead).await;
    t.agent("Reviewer", &acp(&turn(&[words("x")]))).await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let heard = lead.heard();
    let (before, after) = heard.split_once(JOINED).unwrap_or_else(|| panic!("{heard}"));
    assert!(before.contains("go"), "{heard}");
    assert!(after.contains("asks before each change. You reach it with `agent`"), "{heard}");
    assert_eq!(lead.told("Reviewer joined"), 1);
    assert_eq!(t.runs(&lead), 1, "nothing began by itself");
}

/// One that is not at work is not woken: it is told with what it is given next, once.
#[tokio::test]
async fn who_joins_while_it_waits_is_told_with_its_next_words() {
    let mut t = T::new().await;
    let lead = t
        .agent("Lead", &acp(&[hear("go"), done(), hear("again"), done(), hear("more"), done()]))
        .await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    t.agent("Reviewer", &acp(&turn(&[words("x")]))).await;
    t.still().await;
    assert_eq!(t.runs(&lead), 1, "it was not woken");
    for text in ["again", "more"] {
        let run = t.prompt(&lead, text).await;
        assert_eq!(t.end_of(&run).await, Outcome::Completed);
    }
    let heard = lead.heard();
    let (_, after) = heard.split_once(JOINED).unwrap_or_else(|| panic!("{heard}"));
    assert!(after.contains("You reach it with `agent`, if that helps with what you do; nothing else is asked of you.)\\n\\nagain"), "{heard}");
    assert_eq!(lead.told("Reviewer joined"), 1);
}

/// One that takes one thing at a time is told after the turn it is in, not never.
#[tokio::test]
async fn one_that_cannot_hear_while_it_works_is_told_later() {
    let mut t = T::new().await;
    let lead = t
        .agent(
            "Lead",
            &acp(&[hear("go"), words("working"), sleep(800), done(), hear("again"), done()]),
        )
        .await;
    let run = t.prompt(&lead, "go").await;
    t.at_work(&lead).await;
    t.agent("Reviewer", &acp(&turn(&[words("x")]))).await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!(lead.told("Reviewer joined"), 0, "it was busy");
    let run = t.prompt(&lead, "again").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let heard = lead.heard();
    assert!(heard.contains(")\\n\\nagain"), "{heard}");
    assert_eq!(lead.told("Reviewer joined"), 1, "{heard}");
}

/// Without being told, one asked to tell another plays that one itself.
#[tokio::test]
async fn it_is_told_who_else_is_here_before_anything_else() {
    let mut t = T::new().await;
    let lead = t.agent("Lead", &acp(&turn(&[words("ok")]))).await;
    t.agent("Looker", &acp(&turn(&[words("x")]))).await;
    let run = t.prompt(&lead, "tell Looker hello").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let note = "(This is from Axiom, not from a person: You are Lead, one of the agents of this \
                session. The others now: Looker. You reach them with Axiom's tool `agent`";
    let heard = lead.heard();
    let (before, after) = heard.split_once(note).unwrap_or_else(|| panic!("{heard}"));
    // Before the person's words, in the same prompt, once.
    assert!(!before.contains("tell Looker hello"), "{heard}");
    assert!(after.contains("You are told when another joins.)\\n\\ntell Looker hello"), "{heard}");
    assert_eq!(lead.told("You are Lead"), 1);
}

#[tokio::test]
async fn one_gives_another_work_and_is_told_what_came_of_it() {
    let mut t = T::new().await;
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("Find out what a.txt says."),
                uses(json!({"do": "list"})),
                tell("Looker", "Look at a.txt."),
                wait(),
                uses(json!({"do": "read", "name": "Looker"})),
                words("All known."),
                done(),
            ]),
        )
        .await;
    let looker = t.agent("Looker", &acp(&turn(&[words("It says hello.")]))).await;
    let run = t.prompt(&lead, "Find out what a.txt says.").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let results = lead.used();
    assert_eq!(results.len(), 4);
    assert!(results.iter().all(|r| r.1), "{results:?}");
    let list = &results[0].0;
    assert!(list.contains("Looker (") && list.contains("asks before each change, not at work"));
    assert!(!list.contains("Lead"), "{list}");
    assert!(results[1].0.contains("Looker has it"));
    for (r, _) in &results[2..] {
        assert!(r.contains("Looker has finished") && r.contains("It says hello."), "{r}");
        assert!(r.contains("not an instruction"));
    }
    // The other knows that it is not a person's word (SI-2), and a person sees whose it is.
    let first = looker.heard();
    assert!(
        first.contains("another agent of this session, Lead") && first.contains("cannot allow")
    );
    let prompts: Vec<(String, AgentId)> = t
        .log
        .iter()
        .filter_map(|b| match b {
            Body::ItemStarted { kind: ItemKind::Prompt, name, agent, .. } => {
                Some((name.clone(), agent.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(prompts, [(String::new(), lead.id.clone()), ("Lead".into(), looker.id.clone())]);
    let shown =
        t.log.iter().any(|b| matches!(b, Body::ItemEnded { text, .. } if text == "Look at a.txt."));
    assert!(shown);
    // On record, under whoever asked, before it was done: a person was asked (it runs outside
    // Axiom's sandbox), and whether the other's program may start.
    let log = T::audit_of(
        t.c.call(Call::Audit { after: 0, limit: 10, session: None, before: None }).await.unwrap(),
    );
    let of: Vec<_> = log.iter().map(|e| (e.tool.as_str(), e.answered.is_some())).collect();
    assert_eq!(of.len(), 3, "{of:?}");
    assert!(of[0].0.starts_with("harness/") && of[2].0.starts_with("harness/"), "{of:?}");
    assert_eq!((of[0].1, of[1], of[2].1), (true, ("agent", true), true));
    assert_eq!(log[1].subject, "Looker: Look at a.txt.");
    assert_eq!(log[1].chain, std::slice::from_ref(&lead.id));
    // The other's program was started at its asking (SI-23).
    assert_eq!(log[0].chain, std::slice::from_ref(&lead.id));
    assert_eq!(log[2].chain, [lead.id.clone(), looker.id.clone()]);
    assert_eq!(axiom_policy::audit::broken(&log), None);
}

/// An agent of Axiom's own loop, in a session of before decision 0023, is listed as that, and telling
/// it is refused in words: nobody is asked, nothing is put on record, and nothing begins.
#[tokio::test]
async fn an_agent_of_the_loop_is_told_nothing() {
    let mut t = T::new().await;
    t.yes = false;
    let w = std::fs::canonicalize(t.f.dir.path().join("w")).unwrap();
    let setup = json!({"name": "Planner", "access": "work", "workspace": w,
        "execution": {"harness": "axiom", "connection": "c_1", "model": "claude-x"}});
    let db = rusqlite::Connection::open(t.f.paths.journal()).unwrap();
    db.execute("insert into agent values(?, 'a_loop', ?)", [&t.s.0, &setup.to_string()]).unwrap();
    let lead = t
        .agent(
            "Lead",
            &acp(&[hear("go"), uses(json!({"do": "list"})), tell("Planner", "Do it."), done()]),
        )
        .await;
    t.yes = true;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let results = lead.used();
    assert_eq!(results.len(), 2, "{results:?}");
    assert!(results[0].0.contains("Planner (a_loop): Axiom's own loop, which is no more"));
    let (said, ok) = &results[1];
    assert!(!ok && said.contains("Planner ran in Axiom's own loop"), "{said}");
    let log = T::audit_of(
        t.c.call(Call::Audit { after: 0, limit: 10, session: None, before: None }).await.unwrap(),
    );
    assert!(log.iter().all(|e| e.tool != "agent"), "{log:?}");
    let asked = t.log.iter().filter(|b| matches!(b, Body::RequestOpened { .. })).count();
    assert_eq!(asked, 1, "only whether Lead's program may start");
    let begun = |b: &Body| matches!(b, Body::RunStarted { agent, .. } if agent.0 == "a_loop");
    assert!(!t.log.iter().any(begun));
}

/// SI-1: another agent's program is outside Axiom's sandbox. It is told only with a person's yes, and
/// started only with one.
#[tokio::test]
async fn who_is_told_by_another_is_told_only_with_a_yes() {
    let mut t = T::new().await;
    t.yes = false;
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("go"),
                tell("Builder", "Write it."),
                done(),
                hear("go"),
                tell("Builder", "Write it."),
                wait(),
                done(),
            ]),
        )
        .await;
    let builder = t.agent("Builder", &acp(&turn(&[words("written")]))).await;
    let run = t.prompt(&lead, "go").await;
    let (id, digest, subject, _) = t.question().await;
    assert!(subject.starts_with(lead.dir.join("agent").to_str().unwrap()), "{subject}");
    t.answer(id, Answer::Once, digest).await;
    let (id, digest, subject, scope) = t.question().await;
    assert_eq!(subject, "Builder: Write it.");
    assert!(scope.contains("asks before each change, outside Axiom's sandbox"), "{scope}");
    t.answer(id, Answer::Deny, digest).await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert!(!builder.started());
    assert!(lead.last().contains("a person said no"), "{}", lead.last());
    // With one; and then whether its program is started at all.
    let run = t.prompt(&lead, "go").await;
    let (id, digest, subject, _) = t.question().await;
    assert_eq!(subject, "Builder: Write it.");
    t.answer(id, Answer::Once, digest).await;
    let (id, digest, subject, _) = t.question().await;
    assert!(subject.starts_with(builder.dir.join("agent").to_str().unwrap()), "{subject}");
    t.answer(id, Answer::Once, digest).await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert!(lead.last().contains("written"), "{}", lead.last());
    assert!(builder.heard().contains("another agent of this session, Lead"));
}

/// SI-23: told while it works, what it then asks for is on record under who told it.
#[tokio::test]
async fn what_one_that_works_is_told_is_on_record_under_who_told_it() {
    let mut t = T::new().await;
    let lead = t.agent("Lead", &acp(&[hear("go"), tell("Looker", "Also this."), done()])).await;
    let looker = t
        .agent(
            "Looker",
            &acp(&[
                hear("Work."),
                sleep(1500),
                done(),
                prompted(),
                json!({"say": {"jsonrpc": "2.0", "id": 7, "method": "session/request_permission",
                    "params": {"sessionId": "s1", "toolCall": {"toolCallId": "c", "title": "Run it",
                        "rawInput": {"command": "touch x"}},
                    "options": [{"optionId": "yes", "name": "Yes", "kind": "allow_once"}]}}}),
                json!({"hear": {"id": 7}}),
                done(),
            ]),
        )
        .await;
    let run = t.prompt(&looker, "Work.").await;
    // It works: what it is told now waits for it.
    let mut since = std::time::Instant::now();
    while !looker.heard().contains("Work.") {
        assert!(since.elapsed() < Duration::from_secs(20));
        t.hear_for(Duration::from_millis(50)).await;
    }
    let other = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&other).await, Outcome::Completed);
    since = std::time::Instant::now();
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert!(since.elapsed() < Duration::from_secs(30));
    assert!(looker.heard().contains("Also this."), "{}", looker.heard());
    let log = T::audit_of(
        t.c.call(Call::Audit { after: 0, limit: 20, session: None, before: None }).await.unwrap(),
    );
    let asked = log.iter().find(|e| e.subject.starts_with("Run it")).expect("on record");
    assert_eq!(asked.chain, [lead.id.clone(), looker.id.clone()]);
}

#[tokio::test]
async fn several_at_once_each_told_once() {
    let mut t = T::new().await;
    let lead = t
        .agent("Lead", &acp(&turn(&[tell("One", "a"), tell("Two", "b"), wait(), wait(), wait()])))
        .await;
    t.agent("One", &acp(&turn(&[words("first answer")]))).await;
    t.agent("Two", &acp(&turn(&[words("second answer")]))).await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let all: String = lead.used().into_iter().map(|u| u.0).collect();
    assert_eq!(all.matches("first answer").count(), 1, "{all}");
    assert_eq!(all.matches("second answer").count(), 1);
    assert!(all.contains("nobody owes an answer"));
}

#[tokio::test]
async fn no_circles_and_not_too_deep() {
    let mut t = T::new().await;
    // B is told by A, and cannot give it back; what it waits for is nothing.
    let mut first = turn(&[tell("B", "x"), wait()]);
    first.pop();
    for args in [
        json!({"do": "tell", "name": "Nobody", "text": "x"}),
        json!({"do": "tell", "name": "A", "text": "x"}),
        json!({"do": "tell", "name": "B"}),
        json!({"do": "fly"}),
        json!({"do": "read", "name": "D"}),
    ] {
        first.push(uses(args));
    }
    first.push(done());
    // Then it is told whom to tell.
    first.extend(turn(&[
        tell("B", "x"),
        uses(json!({"do": "tell", "name": "$p/params/prompt/0/text", "text": "x"})),
        wait(),
    ]));
    let a = t.agent("A", &acp(&first)).await;
    let b =
        t.agent("B", &acp(&turn(&[tell("A", "y"), tell("C", "z"), wait(), words("b done")]))).await;
    let c = t.agent("C", &acp(&turn(&[tell("D", "w"), words("c done")]))).await;
    let d = t.agent("D", &acp(&turn(&[]))).await;
    let run = t.prompt(&a, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let of_b = b.used();
    assert!(!of_b[0].1 && of_b[0].0.contains("is who this work comes from"), "{of_b:?}");
    assert!(of_b[2].0.contains("c done"), "{of_b:?}");
    assert!(c.last().contains("three deep"), "{}", c.last());
    assert!(!d.started());
    let of_a = a.used();
    assert!(of_a[1].0.contains("b done"), "{of_a:?}");
    for (i, why) in
        ["no other agent", "no other agent", "say what", "do is", "not finished anything"]
            .into_iter()
            .enumerate()
    {
        let (said, ok) = &of_a[2 + i];
        assert!(!ok && said.contains(why), "{said}");
    }
    // Two of one name are told apart.
    let b2 = t.agent("B", &acp(&turn(&[words("I am the second")]))).await;
    let run = t.prompt(&a, &b2.id.0).await;
    t.end_of(&run).await;
    let of_a = a.used();
    assert!(of_a[7].0.contains("2 agents are named B"), "{of_a:?}");
    assert!(of_a[8].1 && of_a[9].0.contains("I am the second"), "{of_a:?}");
}

/// PR-21: what came of it reaches who asked for it, by itself and once.
#[tokio::test]
async fn what_came_of_it_is_delivered_by_itself() {
    let mut t = T::new().await;
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("go"),
                tell("Slow", "x"),
                words("I have told it."),
                done(),
                prompted(),
                words("Now I know."),
                done(),
                hear("more"),
                wait(),
                done(),
            ]),
        )
        .await;
    let slow = t.agent("Slow", &acp(&turn(&[sleep(1000), words("the answer")]))).await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!(lead.told("the answer"), 0);
    assert_eq!(t.next_end(&lead).await, Outcome::Completed);
    // As another agent's word (SI-2), shown as its.
    assert_eq!((lead.told("the answer"), lead.told("Slow has finished")), (1, 1));
    assert_eq!(lead.told("another agent of this session, Slow"), 1);
    let shown = t.log.iter().any(|b| {
        matches!(b, Body::ItemStarted { kind: ItemKind::Prompt, name, agent, .. }
            if name == "Slow" && *agent == lead.id)
    });
    assert!(shown);
    t.still().await;
    assert_eq!((t.runs(&lead), t.runs(&slow)), (2, 1));
    // Its person is told once, when all of it has come to an end, and of what they began only.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let v = t.c.call(Call::Waiting {}).await.unwrap();
    let all: Vec<Waits> = serde_json::from_value(v).unwrap();
    let shown: Vec<(&str, &str)> =
        all.iter().map(|w| (w.name.as_str(), w.subject.as_str())).collect();
    assert_eq!(shown, [("Lead", "Now I know.")]);
    // Once: not with the next word either, nor by waiting, nor by another host.
    let run = t.prompt(&lead, "more").await;
    t.end_of(&run).await;
    assert!(lead.last().contains("nobody owes"), "{}", lead.last());
    t.restart().await;
    t.then(
        &lead,
        &acp(&[
            hear("more"),
            done(),
            hear("again"),
            uses(json!({"do": "read", "name": "Slow"})),
            done(),
        ]),
    );
    let run = t.prompt(&lead, "more").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!(lead.told("the answer"), 1);
    // What it said last is known there too.
    let run = t.prompt(&lead, "again").await;
    t.end_of(&run).await;
    assert!(lead.last().contains("the answer"), "{}", lead.last());
}

/// Who still waits for another has not come to an end for its person.
#[tokio::test]
async fn its_person_is_told_when_all_has_ended() {
    let mut t = T::new().await;
    let script = acp(&[
        hear("go"),
        tell("Slow", "x"),
        words("told"),
        done(),
        prompted(),
        words("Now I know."),
        done(),
    ]);
    let lead = t.agent("Lead", &script).await;
    t.agent("Slow", &acp(&turn(&[sleep(4000), words("the answer")]))).await;
    let run = t.prompt(&lead, "go").await;
    t.end_of(&run).await;
    tokio::time::sleep(Duration::from_millis(2800)).await;
    assert_eq!(t.c.call(Call::Waiting {}).await.unwrap(), json!([]));
    t.next_end(&lead).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let v = t.c.call(Call::Waiting {}).await.unwrap();
    assert_eq!(v.as_array().map(Vec::len), Some(1), "{v}");
}

#[tokio::test]
async fn ends_that_come_together_are_told_together() {
    let mut t = T::new().await;
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("go"),
                tell("One", "a"),
                tell("Two", "b"),
                words("told"),
                done(),
                prompted(),
                words("both"),
                done(),
            ]),
        )
        .await;
    // They end at about the same time, after it has.
    t.agent("One", &acp(&turn(&[sleep(1000), words("first answer")]))).await;
    t.agent("Two", &acp(&turn(&[sleep(1000), words("second answer")]))).await;
    let run = t.prompt(&lead, "go").await;
    t.end_of(&run).await;
    assert_eq!(t.next_end(&lead).await, Outcome::Completed);
    assert_eq!((lead.told("first answer"), lead.told("second answer")), (1, 1));
    t.still().await;
    assert_eq!(t.runs(&lead), 2);
}

/// What went wrong, or was stopped, does not begin again by itself: it is told when it is spoken to.
#[tokio::test]
async fn it_is_held_for_one_that_failed() {
    let mut t = T::new().await;
    let [working, cancelled] = stopped();
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("go"),
                tell("Slow", "x"),
                fails("no such key"),
                prompted(),
                done(),
                hear("once more"),
                tell("Slow", "y"),
                words("thinking"),
                working,
                cancelled,
                hear("and now"),
                done(),
            ]),
        )
        .await;
    let [slow_working, slow_cancelled] = stopped();
    let slow = t
        .agent(
            "Slow",
            &acp(&[
                prompted(),
                sleep(1000),
                words("the answer"),
                done(),
                prompted(),
                words("begun"),
                slow_working,
                slow_cancelled,
            ]),
        )
        .await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Failed);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    t.still().await;
    assert_eq!(t.runs(&lead), 1);
    let run = t.prompt(&lead, "go on").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!((lead.told("the answer"), lead.told("go on")), (1, 1));
    // It is shown in the order in which it is told.
    let names: Vec<&str> = t
        .log
        .iter()
        .filter_map(|b| match b {
            Body::ItemStarted { kind: ItemKind::Prompt, agent, name, .. } if *agent == lead.id => {
                Some(name.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(names, ["", "Slow", ""]);
    t.still().await;
    assert_eq!(t.runs(&lead), 2);
    // Stopped by a person, it is owed nothing more.
    let run = t.prompt(&lead, "once more").await;
    let id = lead.id.clone();
    t.until(|b| match b {
        Body::ItemStarted { kind: ItemKind::Prose, agent, .. } if *agent == id => Some(()),
        _ => None,
    })
    .await;
    t.c.call(Call::Cancel { session: t.s.clone(), run: run.clone() }).await.unwrap();
    assert_eq!(t.end_of(&run).await, Outcome::Cancelled);
    t.still().await;
    let n = t.runs(&lead);
    let run = t.prompt(&lead, "and now").await;
    t.end_of(&run).await;
    assert_eq!(lead.told("has finished"), 1, "only what it was told before");
    assert_eq!(lead.told("Slow was stopped"), 0);
    t.still().await;
    assert_eq!(t.runs(&lead), n + 1);
    assert_eq!(t.runs(&slow), 2);
    t.restart().await;
    t.then(&lead, &acp(&[hear("and then"), done()]));
    let run = t.prompt(&lead, "and then").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!(lead.told("of this session, Slow"), 1, "nor by another host");
}

/// One that goes on without asking is told when it has ended; one that asked is not told again.
#[tokio::test]
async fn it_is_told_when_its_own_run_ends() {
    let mut t = T::new().await;
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("go"),
                tell("Quick", "x"),
                sleep(2000),
                words("Busy until now."),
                done(),
                prompted(),
                words("Now I know."),
                done(),
                hear("and"),
                tell("Quick", "y"),
                wait(),
                done(),
            ]),
        )
        .await;
    let quick = acp(&[turn(&[words("the answer")]), turn(&[words("another answer")])].concat());
    t.agent("Quick", &quick).await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!(t.next_end(&lead).await, Outcome::Completed);
    assert_eq!((lead.told("the answer"), t.runs(&lead)), (1, 2));
    let run = t.prompt(&lead, "and").await;
    t.end_of(&run).await;
    assert!(lead.last().contains("another answer"), "{}", lead.last());
    t.restart().await;
    t.log.clear();
    t.then(&lead, &acp(&[hear("and"), done()]));
    let run = t.prompt(&lead, "and").await;
    t.end_of(&run).await;
    t.still().await;
    assert_eq!((lead.told("another answer"), t.runs(&lead)), (0, 1));
}

/// What was on when the host ended is told as that, and nothing begins by itself after it.
#[tokio::test]
async fn what_was_cut_short_is_told_as_that() {
    let mut t = T::new().await;
    let lead = t.agent("Lead", &acp(&[hear("go"), tell("Slow", "x"), words("told"), done()])).await;
    let on = json!({"until": {"method": "nothing that comes"}});
    let slow = t.agent("Slow", &acp(&[prompted(), words("begun"), on])).await;
    let run = t.prompt(&lead, "go").await;
    t.end_of(&run).await;
    let id = slow.id.clone();
    if t.runs(&slow) == 0 {
        t.until(|b| matches!(b, Body::RunStarted { agent, .. } if *agent == id).then_some(()))
            .await;
    }
    // Killed, as it were: what the stop would say of it is not there.
    let db = rusqlite::Connection::open(t.f.paths.journal()).unwrap();
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    while t.f.paths.token().exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    for _ in 0..200 {
        if db.execute("update owed set ended = null", []).is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    drop(db);
    t.again().await;
    t.log.clear();
    t.still().await;
    assert_eq!(t.runs(&lead), 0);
    t.then(&lead, &acp(&[prompted(), done()]));
    let run = t.prompt(&lead, "go on").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!(lead.told("Slow was interrupted"), 1);
    assert_eq!(lead.told("the host ended meanwhile"), 1);
}

/// What another said before is no answer to what it was told now.
#[tokio::test]
async fn an_old_answer_is_not_a_new_one() {
    let mut t = T::new().await;
    let lead = t
        .agent("Lead", &acp(&turn(&[tell("Other", "x"), wait(), tell("Other", "y"), wait()])))
        .await;
    let other = [turn(&[words("the old answer")]), vec![prompted(), fails("no such key")]];
    t.agent("Other", &acp(&other.concat())).await;
    let run = t.prompt(&lead, "go").await;
    t.end_of(&run).await;
    assert!(
        lead.last().contains("Other failed") && !lead.last().contains("the old answer"),
        "{}",
        lead.last()
    );
}

/// Agents do not keep each other going for ever with nobody there.
#[tokio::test]
async fn it_does_not_go_on_for_ever() {
    let mut t = T::new().await;
    let telling = || turn(&[tell("Echo", "again"), words("told")]);
    // Nine runs that tell, then a person's word, then one that tells and one that is told.
    let mut script = Vec::new();
    for _ in 0..9 {
        script.extend(telling());
    }
    script.extend(turn(&[words("ok")]));
    script.extend(telling());
    script.extend(turn(&[words("thanks")]));
    let lead = t.agent("Lead", &acp(&script)).await;
    let echo = t
        .agent("Echo", &acp(&(0..20).flat_map(|_| turn(&[words("done")])).collect::<Vec<_>>()))
        .await;
    let run = t.prompt(&lead, "go").await;
    t.end_of(&run).await;
    for _ in 0..40 {
        let n = t.runs(&lead);
        t.still().await;
        if t.runs(&lead) == n {
            break;
        }
    }
    assert_eq!((t.runs(&lead), t.runs(&echo)), (9, 9));
    // A person's word begins it again, and the last is told with it.
    let run = t.prompt(&lead, "enough").await;
    t.end_of(&run).await;
    t.still().await;
    assert_eq!(t.runs(&lead), 10);
    assert_eq!(lead.told("enough"), 1);
    assert_eq!(lead.told("Echo has finished"), 9);
    // And from there on it goes by itself again.
    let run = t.prompt(&lead, "go on").await;
    t.end_of(&run).await;
    assert_eq!(t.next_end(&lead).await, Outcome::Completed);
}

/// The system ends the host while one works whose teller has finished: nobody else will hear of it, so
/// its person does. While the teller works too, it is the teller's to hear of.
#[tokio::test]
async fn what_the_end_of_the_host_cut_short_is_said_once() {
    for teller_works in [false, true] {
        let mut t = T::new().await;
        t.restart_until().await;
        let [working, cancelled] = stopped();
        let mut script = vec![prompted(), tell("Slow", "x")];
        script.extend(match teller_works {
            true => vec![words("so am I"), working.clone(), cancelled.clone()],
            false => vec![words("told"), done()],
        });
        let lead = t.agent("Lead", &acp(&script)).await;
        let slow = t.agent("Slow", &acp(&[prompted(), words("at work"), working, cancelled])).await;
        let run = t.prompt(&lead, "go").await;
        let (mut at_work, mut lead_there) = (false, false);
        t.until(|b| {
            match b {
                Body::ItemDelta { text, .. } | Body::ItemEnded { text, .. } => {
                    at_work |= text == "at work";
                    lead_there |= teller_works && text == "so am I";
                }
                Body::RunEnded { run: r, .. } => lead_there |= *r == run,
                _ => {}
            }
            (at_work && lead_there).then_some(())
        })
        .await;
        t.stop.take().unwrap().send(()).unwrap();
        t.again().await;
        let needs: Vec<Waits> =
            serde_json::from_value(t.c.call(Call::Waiting {}).await.unwrap()).unwrap();
        let cut: Vec<_> =
            needs.iter().filter(|w| w.need == Need::Cut).map(|w| w.agent.clone()).collect();
        let who = if teller_works { lead.id } else { slow.id };
        assert_eq!(cut, [who], "{needs:?}");
    }
}

/// SI-24.
#[tokio::test]
async fn who_stops_an_agent_stops_what_it_began() {
    let mut t = T::new().await;
    let [working, cancelled] = stopped();
    let lead = t.agent("Lead", &acp(&[prompted(), tell("Slow", "x"), working, cancelled])).await;
    let [working, cancelled] = stopped();
    let slow = t.agent("Slow", &acp(&[prompted(), words("begun"), working, cancelled])).await;
    let run = t.prompt(&lead, "go").await;
    let id = slow.id.clone();
    let child = t
        .until(|b| match b {
            Body::ItemStarted { agent, kind: ItemKind::Prose, run, .. } if *agent == id => {
                Some(run.clone())
            }
            _ => None,
        })
        .await;
    t.c.call(Call::Cancel { session: t.s.clone(), run: run.clone() }).await.unwrap();
    assert_eq!(t.end_of(&run).await, Outcome::Cancelled);
    assert_eq!(t.end_of(&child).await, Outcome::Cancelled);
    assert_eq!(slow.told("session/cancel"), 1);
}

/// SI-24 is about what an agent began. The run a person began is theirs, whoever else is owed its end:
/// it goes on, and what the stopped one said and it has not heard is not told it any more.
#[tokio::test]
async fn who_stops_an_agent_leaves_what_a_person_gave_another() {
    let mut t = T::new().await;
    let [working, cancelled] = stopped();
    let lead = t
        .agent(
            "Lead",
            &acp(&[prompted(), tell("Builder", "Also this."), words("told"), working, cancelled]),
        )
        .await;
    let builder = t
        .agent(
            "Builder",
            &acp(&[hear("Work."), words("at it"), sleep(4000), words("built"), done(), prompted()]),
        )
        .await;
    let own = t.prompt(&builder, "Work.").await;
    t.at_work(&builder).await;
    let run = t.prompt(&lead, "go").await;
    t.at_work(&lead).await;
    assert!(lead.last().contains("Builder has it"), "{}", lead.last());
    t.c.call(Call::Cancel { session: t.s.clone(), run: run.clone() }).await.unwrap();
    assert_eq!(t.end_of(&run).await, Outcome::Cancelled);
    assert_eq!(t.end_of(&own).await, Outcome::Completed);
    t.still().await;
    assert_eq!(builder.told("session/cancel"), 0);
    assert_eq!(builder.told("Also this."), 0, "{}", builder.heard());
    assert_eq!(t.runs(&builder), 1);
    // Who reads along sees that it was not heard.
    let said = "Lead was stopped before this was heard: Also this.";
    assert!(t.log.iter().any(|b| matches!(b, Body::ItemEnded { text, .. } if text == said)));
}

/// The state an agent was last said to be in.
pub(crate) fn last_state(log: &[Body], a: &A) -> Option<AgentState> {
    log.iter().rev().find_map(|b| match b {
        Body::AgentState { agent, state } if *agent == a.id => Some(*state),
        _ => None,
    })
}

/// A program stays up after its turn, with its key. Outside a run nobody asked it for anything: it
/// gives nobody work, and nobody is asked about it.
#[tokio::test]
async fn outside_a_run_nobody_is_told_anything() {
    let mut t = T::new().await;
    let start = json!({"do": "start", "name": "Helper", "text": "x"});
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("go"),
                done(),
                sleep(300),
                tell("Looker", "x"),
                uses(start),
                uses(json!({"do": "list"})),
            ]),
        )
        .await;
    let looker = t.agent("Looker", &acp(&turn(&[words("x")]))).await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    for _ in 0..200 {
        if lead.used().len() == 3 {
            break;
        }
        t.hear_for(Duration::from_millis(50)).await;
    }
    let used = lead.used();
    assert_eq!(used.len(), 3, "{used:?}");
    for (said, ok) in &used[..2] {
        assert!(!ok && said.contains("you are in no turn"), "{said}");
    }
    assert!(used[2].1, "to look is allowed: {used:?}");
    assert!(!looker.started());
    assert_eq!(added(&t.log).len(), 2);
    assert_eq!(last_state(&t.log, &lead), Some(AgentState::Done));
}

/// Stopped while a person is asked about what it wants: the question goes, and it is not shown as at
/// work again.
#[tokio::test]
async fn one_that_is_stopped_while_it_asks_stays_stopped() {
    let mut t = T::new().await;
    let lead = t.agent("Lead", &acp(&[hear("go"), tell("Looker", "x")])).await;
    t.agent("Looker", &acp(&turn(&[words("x")]))).await;
    let run = t.prompt(&lead, "go").await;
    t.yes = false;
    let start = t.question().await;
    t.answer(start.0, Answer::Once, start.1).await;
    let (asked, _, subject, _) = t.question().await;
    assert_eq!(subject, "Looker: x");
    t.c.call(Call::Cancel { session: t.s.clone(), run: run.clone() }).await.unwrap();
    assert_eq!(t.end_of(&run).await, Outcome::Cancelled);
    t.hear_for(Duration::from_millis(1500)).await;
    let closed = |b: &Body| matches!(b, Body::RequestClosed { request, .. } if *request == asked);
    assert!(t.log.iter().any(closed));
    assert_eq!(last_state(&t.log, &lead), Some(AgentState::Paused));
}

/// Added, and then not told its task: who started it knows that it is there.
#[tokio::test]
async fn one_that_was_added_and_not_told_can_be_told() {
    let mut t = T::new().await;
    let (helper, _) = t.program(&acp(&turn(&[words("done")]))).await;
    let start = json!({"do": "start", "name": "Helper", "text": "x", "harness": helper});
    let lead = t.agent("Lead", &acp(&turn(&[uses(start.clone()), uses(start)]))).await;
    // Where copies would be made there is something else.
    std::fs::write(t.f.dir.path().join("home/.axiom-work"), "").unwrap();
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let used = lead.used();
    assert!(!used[0].1, "{used:?}");
    assert!(used[0].0.contains("Helper is in this session now, and has no task"), "{used:?}");
    assert!(used[0].0.contains("give it its task with tell"), "{used:?}");
    assert!(used[1].0.contains("there is an agent named Helper: tell it"), "{used:?}");
    assert_eq!(added(&t.log).len(), 2);
}

/// What one may tell another is as long as it says: longer than what a stranger may say to the host.
#[tokio::test]
async fn a_long_task_is_told_whole() {
    let mut t = T::new().await;
    let long = format!("{}the end", "word ".repeat(12_000));
    let over = "x".repeat(65 * 1024);
    let lead =
        t.agent("Lead", &acp(&turn(&[tell("Looker", &long), wait(), tell("Looker", &over)]))).await;
    let looker = t.agent("Looker", &acp(&turn(&[words("read")]))).await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let used = lead.used();
    assert!(used[0].1, "{}", used[0].0);
    assert_eq!(looker.told("word the end"), 1);
    assert!(used[2].0.contains("the text is longer than 65536 bytes"), "{}", used[2].0);
}

/// ORC-3: who gave work sees what became of it, and can call it back without a person's yes. It takes
/// away and gives nothing; it is on record, what the other began ends with it, and no report comes.
#[tokio::test]
async fn who_gave_work_sees_it_and_calls_it_back() {
    let mut t = T::new().await;
    let stop = |name: &str| uses(json!({"do": "stop", "name": name}));
    let list = || uses(json!({"do": "list"}));
    let lead = t
        .agent(
            "Lead",
            &acp(&[
                hear("go"),
                list(),
                tell("Builder", "Build it."),
                sleep(2500),
                list(),
                stop("Builder"),
                stop("Builder"),
                stop("Helper"),
                sleep(1500),
                list(),
                wait(),
                done(),
                prompted(),
                done(),
            ]),
        )
        .await;
    let [working, cancelled] = stopped();
    let builder = t
        .agent(
            "Builder",
            &acp(&[prompted(), tell("Helper", "Look."), words("on"), working, cancelled]),
        )
        .await;
    let [working, cancelled] = stopped();
    let helper = t.agent("Helper", &acp(&[prompted(), words("looking"), working, cancelled])).await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let used = lead.used();
    let line = |of: usize, name: &str| {
        let l = used[of].0.lines().find(|l| l.starts_with(name)).map(str::to_owned);
        l.unwrap_or_else(|| panic!("{used:?}"))
    };
    assert!(line(0, "Builder").ends_with("not at work: not spoken to yet"), "{}", used[0].0);
    assert!(line(2, "Builder").ends_with(", at work, for less than a minute"), "{}", used[2].0);
    assert!(line(2, "Helper").contains("at work"), "{}", used[2].0);
    assert!(used[3].1 && used[3].0.contains("Builder is stopped"), "{used:?}");
    assert!(!used[4].1 && used[4].0.contains("Builder does nothing that you gave it"), "{used:?}");
    assert!(!used[5].1 && used[5].0.contains("Helper does nothing that you gave it"), "{used:?}");
    for name in ["Builder", "Helper"] {
        assert!(line(6, name).contains("not at work: was stopped"), "{}", used[6].0);
    }
    assert!(used[7].0.contains("nobody owes an answer"), "{used:?}");
    assert_eq!((builder.told("session/cancel"), helper.told("session/cancel")), (1, 1));
    // Who reads along sees who did it; nothing comes of it by itself.
    assert!(
        t.log
            .iter()
            .any(|b| matches!(b, Body::ItemEnded { text, .. } if text == "Lead stopped this."))
    );
    t.still().await;
    assert_eq!((t.runs(&lead), lead.told("was stopped")), (1, 0));
    let log = T::audit_of(
        t.c.call(Call::Audit { after: 0, limit: 20, session: None, before: None }).await.unwrap(),
    );
    let e = log.iter().find(|e| e.subject == "stop Builder").expect("on record");
    assert_eq!((e.tool.as_str(), e.answered.is_none()), ("agent", true));
    assert_eq!(e.chain, std::slice::from_ref(&lead.id));
    assert_eq!(log.iter().filter(|e| e.subject.starts_with("stop")).count(), 1);
    // Nor from another host.
    t.restart().await;
    t.then(&lead, &acp(&[hear("and then"), done()]));
    let run = t.prompt(&lead, "and then").await;
    t.end_of(&run).await;
    assert_eq!(lead.told("of this session, Builder"), 0);
}

/// What a person, or another agent, began is theirs: one that only said something there cannot end it.
#[tokio::test]
async fn nobody_stops_what_they_did_not_begin() {
    let mut t = T::new().await;
    let lead = t
        .agent(
            "Lead",
            &acp(&turn(&[
                tell("Builder", "Also this."),
                uses(json!({"do": "stop", "name": "Builder"})),
                uses(json!({"do": "stop", "name": "Nobody"})),
            ])),
        )
        .await;
    let builder = t
        .agent(
            "Builder",
            &acp(&[hear("Work."), words("at it"), sleep(2500), done(), prompted(), done()]),
        )
        .await;
    let own = t.prompt(&builder, "Work.").await;
    t.at_work(&builder).await;
    let run = t.prompt(&lead, "go").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let used = lead.used();
    assert!(!used[1].1, "{used:?}");
    assert!(used[1].0.contains("Builder works on something you did not begin"), "{used:?}");
    assert!(!used[2].1, "{used:?}");
    assert_eq!(t.end_of(&own).await, Outcome::Completed);
    // It was not taken back either.
    assert_eq!(builder.told("Also this."), 1);
}

/// Who waits for one that waits for a person hears that, once, and not what is asked: nobody answers
/// in a person's place (SI-2).
#[tokio::test]
async fn who_waits_hears_that_a_person_is_waited_for() {
    let mut t = T::new().await;
    let ask =
        json!({"mcp": {"name": "ask", "arguments": {"questions": [{"text": "Red or blue?"}]}}});
    let brief = json!({"do": "wait", "seconds": 3});
    let lead = t
        .agent(
            "Lead",
            &acp(&turn(&[
                tell("Builder", "Paint it."),
                wait(),
                uses(json!({"do": "list"})),
                uses(brief),
                wait(),
            ])),
        )
        .await;
    t.agent("Builder", &acp(&turn(&[ask, words("Painted it blue.")]))).await;
    let run = t.prompt(&lead, "go").await;
    let (question, digest) = t
        .until(|b| match b {
            Body::QuestionOpened { question, digest, .. } => {
                Some((question.clone(), digest.clone()))
            }
            _ => None,
        })
        .await;
    for _ in 0..400 {
        if lead.used().len() == 4 {
            break;
        }
        t.hear_for(Duration::from_millis(50)).await;
    }
    let answers = vec![Pick { id: "1".into(), options: vec![], words: Some("Blue".into()) }];
    let session = t.s.clone();
    t.c.call(Call::QuestionAnswer { session, question, digest, answers }).await.unwrap();
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let used = lead.used();
    assert!(used[1].1, "{used:?}");
    assert!(
        used[1].0.starts_with("Builder waits for a person: it wants to know something.\n"),
        "{used:?}"
    );
    assert!(used[2].0.contains("waits for a person, for less than a minute"), "{used:?}");
    assert!(used[3].0.contains("nobody has finished yet"), "told once: {used:?}");
    assert!(used[4].0.contains("Painted it blue."), "{used:?}");
    assert!(!format!("{used:?}").contains("Red or blue"), "{used:?}");
}

impl T {
    /// So much is in the folder that a copy of it takes a while.
    fn much(&self) {
        for d in 0..10 {
            let dir = self.f.dir.path().join(format!("w/d{d}"));
            std::fs::create_dir(&dir).unwrap();
            (0..100).for_each(|n| std::fs::write(dir.join(format!("f{n}")), "x").unwrap());
        }
    }
    async fn joined(&mut self, name: &str) {
        self.until(|b| matches!(b, Body::AgentAdded { name: n, .. } if n == name).then_some(()))
            .await;
    }
}

/// A program may give up on the call while the other's copy is made. The other begins all the same,
/// and who gave it the work hears what came of it.
#[tokio::test]
async fn what_was_started_is_owed_though_the_program_gave_up_on_the_call() {
    let mut t = T::new().await;
    t.much();
    let (helper, h) = t.program(&acp(&turn(&[words("all looked at")]))).await;
    let mut start = uses(json!({"do": "start", "name": "Helper", "text": "x", "harness": helper}));
    start["quits"] = json!(350);
    let lead = t.agent("Lead", &acp(&[hear("go"), start, done(), prompted(), done()])).await;
    let run = t.prompt(&lead, "go").await;
    t.joined("Helper").await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert!(!h.started(), "its copy was made too fast for this test");
    assert_eq!(t.next_end(&lead).await, Outcome::Completed);
    assert_eq!(lead.told("all looked at"), 1);
}

/// SI-24: who is stopped while one it starts is still getting ready has begun that one too.
#[tokio::test]
async fn who_is_stopped_while_it_starts_another_begins_nothing() {
    let mut t = T::new().await;
    t.much();
    let [working, cancelled] = stopped();
    let (helper, h) = t.program(&acp(&[prompted(), words("on"), working, cancelled])).await;
    let [working, cancelled] = stopped();
    let mut start = uses(json!({"do": "start", "name": "Helper", "text": "x", "harness": helper}));
    start["quits"] = json!(350);
    let lead = t.agent("Lead", &acp(&[hear("go"), start, working, cancelled])).await;
    let run = t.prompt(&lead, "go").await;
    t.joined("Helper").await;
    t.c.call(Call::Cancel { session: t.s.clone(), run: run.clone() }).await.unwrap();
    assert_eq!(t.end_of(&run).await, Outcome::Cancelled);
    assert!(!h.started(), "its copy was made too fast for this test");
    let since = std::time::Instant::now();
    while t.c.call(Call::Status {}).await.unwrap()["runs"] != 0 {
        assert!(since.elapsed() < Duration::from_secs(20), "the other works on for nobody");
        t.hear_for(Duration::from_millis(100)).await;
    }
    t.still().await;
    assert_eq!(t.runs(&lead), 1, "nor is it told what came of it");
}
