//! Agents that work apart, through the real socket: their copy of the folder is made, worked in, and
//! brought in as a person says. Each agent is a program of the person's own that plays a script
//! (`harness/tests/fake`): what it is told, it runs with `/bin/sh` where it was started, as a
//! harness's own tool would. No real harness is run. What only Axiom's own loop does in a copy is in
//! `with_the_loop`, whose model is a server that answers from a script; it goes with the loop
//! (decision 0023).
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use axiom_host::{Config, client::Client, connections::MemoryVault};
use axiom_proto::*;
use serde_json::{Value, json};

mod common;
use common::*;
#[path = "common/apart.rs"]
mod apart;
#[path = "../../engine/tests/common/server.rs"]
mod server;
use apart::{file, git, paths, seen};

const FAKE: &str = env!("CARGO_BIN_EXE_host-fake-agent");

/// A session on a folder, with agents whose programs play a script.
struct T {
    f: Fixture,
    c: Client,
    s: SessionId,
    /// Each agent's program's folder: what it plays, what it was started with and heard.
    programs: HashMap<AgentId, PathBuf>,
}

impl T {
    fn config(f: &Fixture) -> Config {
        let mut c = Config::new(f.paths.clone());
        c.home = Some(f.dir.path().join("home"));
        c.vault = Arc::new(MemoryVault::default());
        c.programs = Some(vec![f.dir.path().join("bin")]);
        c
    }
    async fn new() -> Self {
        let f = fixture();
        for d in ["w", "home", "bin"] {
            std::fs::create_dir(f.dir.path().join(d)).unwrap();
        }
        f.serve_with(Self::config(&f));
        let mut c = f.client().await;
        let w = Some(f.dir.path().join("w").to_str().unwrap().to_owned());
        let v = c.call(Call::SessionCreate { title: "S".into(), workspace: w }).await.unwrap();
        let s = SessionId(v["session"].as_str().unwrap().into());
        c.call(Call::Follow { session: s.clone(), after: 0 }).await.unwrap();
        Self { f, c, s, programs: HashMap::new() }
    }
    async fn restart(&mut self) {
        self.c.call(Call::Shutdown { force: true }).await.unwrap();
        while self.f.paths.token().exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.f.serve_with(Self::config(&self.f));
        self.c = self.f.client().await;
        let v = self.c.call(Call::SessionList { limit: 1, offset: 0 }).await.unwrap();
        let after = v[0]["last_seq"].as_u64().unwrap();
        self.c.call(Call::Follow { session: self.s.clone(), after }).await.unwrap();
    }
    fn path(&self, n: &str) -> PathBuf {
        self.f.dir.path().join("w").join(n)
    }
    fn write(&self, n: &str, text: &str) {
        std::fs::create_dir_all(self.path(n).parent().unwrap()).unwrap();
        std::fs::write(self.path(n), text).unwrap();
    }
    fn file(&self, n: &str) -> Option<String> {
        std::fs::read_to_string(self.path(n)).ok()
    }
    fn copy_of(&self, a: &AgentId) -> PathBuf {
        self.f.dir.path().join("home/.axiom-work").join(&self.s.0).join(&a.0)
    }
    fn copied(&self, a: &AgentId, n: &str) -> Option<String> {
        std::fs::read_to_string(self.copy_of(a).join(n)).ok()
    }
    /// An agent whose program runs whatever it is told, each time it is started.
    async fn agent(&mut self, name: &str, apart: bool) -> AgentId {
        self.playing(name, apart, &runs()).await
    }
    /// An agent whose program, one of the person's own (0016), plays `script` each time it is started.
    async fn playing(&mut self, name: &str, apart: bool, script: &[Value]) -> AgentId {
        let dir = self.f.dir.path().join(format!("program{}", self.programs.len() + 1));
        std::fs::create_dir(&dir).unwrap();
        let dir = std::fs::canonicalize(dir).unwrap();
        std::fs::copy(FAKE, dir.join("agent")).unwrap();
        let text: String = script.iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(dir.join("script.jsonl"), text).unwrap();
        let call = Call::ProgramSet {
            harness: None,
            account: None,
            name: Some(format!("Program of {name}")),
            path: Some(dir.join("agent").to_str().unwrap().to_owned()),
            args: vec![],
            vars: vec![],
        };
        let harness = self.c.call(call).await.unwrap()["harness"].as_str().unwrap().to_owned();
        let call = Call::AgentAdd {
            session: self.s.clone(),
            name: name.into(),
            execution: Execution { harness, ..Execution::default() },
            access: Access::Ask,
            trust: true,
            instructions: vec![],
            apart,
            plan: false,
        };
        let a = AgentId(self.c.call(call).await.unwrap()["agent"].as_str().unwrap().into());
        self.programs.insert(a.clone(), dir);
        a
    }
    /// Where its program was started last.
    fn started_in(&self, a: &AgentId) -> String {
        let seen = std::fs::read_to_string(self.programs[a].join("seen.json")).unwrap();
        serde_json::from_str::<Value>(&seen).unwrap()["cwd"].as_str().unwrap().to_owned()
    }
    /// All its program was told, over all its starts.
    fn heard(&self, a: &AgentId) -> String {
        std::fs::read_to_string(self.programs[a].join("heard.jsonl")).unwrap_or_default()
    }
    /// It is told to run this, and does. Its program is given only the folders of its own to look in
    /// for programs; the command also looks where this test does.
    async fn does(&mut self, a: &AgentId, command: &str) -> (Outcome, Option<String>) {
        let path = std::env::var("PATH").unwrap();
        self.say(a, &format!("PATH=\"$PATH:{path}\"; {command}")).await.unwrap();
        self.ended().await
    }
    async fn tell(&mut self, a: &AgentId) -> Result<Value, axiom_host::client::ClientError> {
        self.say(a, "true").await
    }
    async fn say(
        &mut self,
        a: &AgentId,
        text: &str,
    ) -> Result<Value, axiom_host::client::ClientError> {
        let (session, agent) = (self.s.clone(), a.clone());
        self.c.call(Call::Prompt { session, agent, text: text.into(), key: None }).await
    }
    /// What a person is asked meanwhile, they allow once: that its program may be started.
    async fn answer_all(&mut self, e: Body) -> Option<(Outcome, Option<String>)> {
        match e {
            Body::RunEnded { outcome, error, .. } => return Some((outcome, error)),
            Body::RequestOpened { request, digest, .. } => {
                let (session, answer) = (self.s.clone(), Answer::Once);
                let call = Call::Answer { session, request, answer, digest, words: None };
                self.c.call(call).await.unwrap();
            }
            _ => {}
        }
        None
    }
    async fn ended(&mut self) -> (Outcome, Option<String>) {
        loop {
            let m = self.c.next_within(LONG).await.unwrap().expect("the run ends");
            let Message::Events { events, .. } = m else { continue };
            for e in events {
                if let Some(end) = self.answer_all(e.body).await {
                    return end;
                }
            }
        }
    }
    /// Its program has been told what to do, and is at it.
    async fn at_work(&mut self, a: &AgentId) {
        let since = std::time::Instant::now();
        while !self.heard(a).contains("session/prompt") {
            assert!(since.elapsed() < LONG, "never told: {}", self.heard(a));
            let Ok(Some(Message::Events { events, .. })) =
                self.c.next_within(Duration::from_millis(20)).await
            else {
                continue;
            };
            for e in events {
                assert!(self.answer_all(e.body).await.is_none(), "it ended");
            }
        }
    }
    async fn changes(&mut self, a: &AgentId) -> CopyChanges {
        let call = Call::CopyChanges { session: self.s.clone(), agent: a.clone() };
        serde_json::from_value(self.c.call(call).await.unwrap()).unwrap()
    }
    async fn bring(&mut self, a: &AgentId, all: &[&str]) -> Value {
        let c = self.changes(a).await;
        let files =
            c.files.into_iter().filter(|f| all.contains(&f.path.as_str())).map(seen).collect();
        let call = Call::CopyBring { session: self.s.clone(), agent: a.clone(), files };
        self.c.call(call).await.unwrap()
    }
    async fn remove(&mut self, a: &AgentId, lose: bool) -> Result<Value, WireError> {
        let call = Call::CopyRemove { session: self.s.clone(), agent: a.clone(), lose };
        match self.c.call(call).await {
            Err(axiom_host::client::ClientError::Refused(e)) => Err(e),
            r => Ok(r.unwrap()),
        }
    }
    /// What was put on record of copies.
    async fn record(&mut self) -> Vec<String> {
        let v = self.c.call(Call::Audit { after: 0, limit: 200 }).await.unwrap();
        let all: Vec<axiom_policy::audit::Entry> = serde_json::from_value(v).unwrap();
        all.into_iter().filter(|e| e.tool == "copy").map(|e| e.subject).collect()
    }
}

// What a program plays.

fn acp(more: &[Value]) -> Vec<Value> {
    let mut all = vec![
        json!({"hear": {"method": "initialize"}}),
        json!({"say": {"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {}}}}),
        json!({"hear": {"method": "session/new"}}),
        json!({"say": {"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1"}}}),
    ];
    all.extend_from_slice(more);
    all
}
/// Its next prompt.
fn prompted() -> Value {
    json!({"until": {"method": "session/prompt"}, "as": "p"})
}
/// What it was prompted with, it runs: waited for, or left to run.
fn run_it(wait: bool) -> Value {
    json!({"sh": "$p/params/prompt/0/text", "wait": wait})
}
/// The end of the turn it was prompted to.
fn done() -> Value {
    json!({"say": {"jsonrpc": "2.0", "id": "$p/id", "result": {"stopReason": "end_turn"}}})
}
/// Turn after turn, it runs what it is told.
fn runs() -> Vec<Value> {
    let mut all = Vec::new();
    for _ in 0..20 {
        all.extend([prompted(), run_it(true), done()]);
    }
    acp(&all)
}

#[tokio::test]
async fn an_agent_works_apart_and_a_person_brings_it_in() {
    let mut t = T::new().await;
    let w = t.f.dir.path().join("w");
    git(&w, &["init", "-q", "-b", "trunk"]);
    t.write(".gitignore", "/target\n");
    t.write("a.txt", "one\n");
    t.write("b.txt", "two\n");
    t.write("target/tracked", "t");
    git(&w, &["add", "-A"]);
    git(&w, &["add", "-f", "target/tracked"]);
    git(&w, &["commit", "-q", "-m", "first"]);
    t.write("a.txt", "one and not committed\n");
    t.write("target/big", "x");
    let a = t.agent("Builder", true).await;
    // Nothing before it is spoken to.
    assert_eq!(t.changes(&a).await, CopyChanges::default());
    assert!(!t.copy_of(&a).exists());
    let (o, e) = t
        .does(
            &a,
            "pwd > where; echo agent > a.txt; mkdir -p new && echo n > new/n.txt; rm b.txt; \
             git log --oneline > log; ls target > seen",
        )
        .await;
    assert_eq!((o, e), (Outcome::Completed, None));
    // Its program begins there.
    let copy = std::fs::canonicalize(t.copy_of(&a)).unwrap();
    assert_eq!(t.started_in(&a), copy.to_str().unwrap());
    assert_eq!(t.copied(&a, "where").unwrap().trim(), copy.to_str().unwrap());
    assert!(t.copied(&a, "log").unwrap().contains("first"), "git says what there was");
    // What git ignores is not there, but for what it tracks all the same.
    assert_eq!(t.copied(&a, "seen").as_deref(), Some("tracked\n"));
    // None of it is in the folder.
    assert_eq!(t.file("a.txt").as_deref(), Some("one and not committed\n"));
    assert!(t.file("b.txt").is_some() && t.file("where").is_none());
    let c = t.changes(&a).await;
    assert!(c.made && c.whole && c.back.is_none());
    assert_eq!(
        paths(&c),
        [
            ("a.txt", "changed"),
            ("b.txt", "removed"),
            ("log", "new"),
            ("new/n.txt", "new"),
            ("seen", "new"),
            ("where", "new"),
        ]
    );
    let diff = file(&c, "a.txt").diff.clone().unwrap();
    assert!(diff.contains("-one and not committed\n+agent\n"), "{diff}");
    assert!(c.files.iter().all(|f| !f.clash && f.never.is_none() && f.others.is_empty()));

    let r = t.bring(&a, &["a.txt", "b.txt", "new/n.txt"]).await;
    assert_eq!(r, json!({"brought": ["a.txt", "b.txt", "new/n.txt"], "left": []}));
    assert_eq!(t.file("a.txt").as_deref(), Some("agent\n"));
    assert_eq!(t.file("new/n.txt").as_deref(), Some("n\n"));
    assert_eq!((t.file("b.txt"), t.file("log")), (None, None));
    let c = t.changes(&a).await;
    let back = c.back.clone().unwrap();
    assert_eq!(back.files, 3);
    assert!(c.files.iter().all(|f| f.path != "a.txt" && f.path != "b.txt"));
    let record = t.record().await;
    assert!(record[0].starts_with("brought in: a.txt (") && record[0].contains("b.txt (removed)"));

    let (session, id) = (t.s.clone(), back.id);
    // Put back, but not over what has been changed since.
    t.write("a.txt", "mine\n");
    let back = |id: &str| Call::CopyBack {
        session: SessionId(session.0.clone()),
        agent: a.clone(),
        back: id.into(),
    };
    assert!(t.c.call(back("q_x")).await.is_err(), "not another than was shown");
    let call = back(&id);
    let r = t.c.call(call.clone()).await.unwrap();
    assert_eq!(r["back"], json!(["b.txt", "new/n.txt"]));
    assert_eq!(r["left"], json!([{"path": "a.txt", "why": "it has changed since"}]));
    assert_eq!((t.file("b.txt").as_deref(), t.file("new/n.txt")), (Some("two\n"), None));
    t.write("a.txt", "agent\n");
    assert_eq!(t.c.call(call).await.unwrap()["back"], json!(["a.txt"]));
    assert_eq!(t.file("a.txt").as_deref(), Some("one and not committed\n"));
    assert!(paths(&t.changes(&a).await).contains(&("a.txt", "changed")));

    // It is there after the host has been away, and its program begins there again.
    t.restart().await;
    assert!(paths(&t.changes(&a).await).contains(&("a.txt", "changed")));
    t.does(&a, "cat a.txt >> again").await;
    assert_eq!(t.copied(&a, "again").as_deref(), Some("agent\n"));
    assert_eq!(t.started_in(&a), copy.to_str().unwrap());

    // Thrown away only with a word to it, and then there is another.
    let e = t.remove(&a, false).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Busy);
    assert!(e.message.contains("are in it only"), "{}", e.message);
    assert!(t.copy_of(&a).exists());
    t.remove(&a, true).await.unwrap();
    assert!(!t.copy_of(&a).exists());
    assert!(!t.changes(&a).await.made);
    // It can be set up as another, as any agent.
    let (session, access) = (t.s.clone(), Some(Access::Ask));
    let set = Call::AgentSet { session, agent: a.clone(), execution: None, access, plan: None };
    t.c.call(set).await.unwrap();
    t.does(&a, "true").await;
    assert_eq!(t.copied(&a, "a.txt").as_deref(), Some("one and not committed\n"));
    assert_eq!(t.changes(&a).await.files, []);
    assert_eq!(t.started_in(&a), copy.to_str().unwrap());
    t.remove(&a, false).await.unwrap();
    assert!(t.record().await.len() >= 5);
}

#[tokio::test]
async fn what_is_shown_is_what_is_brought_in() {
    let mut t = T::new().await;
    t.write("a.txt", "one\n");
    t.write("b.txt", "two\n");
    let a = t.agent("Builder", true).await;
    t.does(&a, "echo agent > a.txt; echo agent > b.txt; echo x > .envrc").await;
    let own = t.s.clone();
    let bring =
        |files: Vec<CopySeen>| Call::CopyBring { session: own.clone(), agent: a.clone(), files };
    let seen = |path: &str, digest: Option<&str>| CopySeen {
        path: path.into(),
        digest: digest.map(Into::into),
        run: false,
        there: None,
    };
    let c: CopyChanges = {
        let call = Call::CopyChanges { session: t.s.clone(), agent: a.clone() };
        serde_json::from_value(t.c.call(call).await.unwrap()).unwrap()
    };
    let digest = c.files.iter().find(|f| f.path == "a.txt").unwrap().digest.clone().unwrap();
    // Changed after it was shown; another digest; none; a name that is not below the folder. What
    // the folder has is as it was shown.
    let as_shown =
        |p: &str, digest| CopySeen { there: file(&c, p).there.clone(), ..seen(p, digest) };
    let call = bring(vec![
        as_shown("a.txt", Some("other")),
        as_shown("b.txt", None),
        seen("../w/a.txt", None),
        seen("../evil", Some(&digest)),
        seen("/etc/x", Some(&digest)),
    ]);
    let r = t.c.call(call).await.unwrap();
    assert_eq!(r["brought"].as_array().map(Vec::len), Some(0), "{r}");
    assert_eq!(r["left"].as_array().map(Vec::len), Some(5), "{r}");
    // The folder's own has changed, whether that was shown or not.
    let there = file(&c, "a.txt").there.clone();
    std::fs::write(t.path("a.txt"), "mine\n").unwrap();
    let mut mine = t.changes(&a).await;
    let now = mine.files.remove(mine.files.iter().position(|f| f.path == "a.txt").unwrap()).there;
    for there in [there, now, None] {
        let shown = CopySeen { there, ..seen("a.txt", Some(&digest)) };
        let call = bring(vec![shown, seen(".envrc", Some(&digest))]);
        let r = t.c.call(call).await.unwrap();
        assert_eq!(r["brought"], json!([]), "{r}");
    }
    assert_eq!(t.file("a.txt").as_deref(), Some("mine\n"));
    assert_eq!(t.file("b.txt").as_deref(), Some("two\n"));
    assert!(t.c.call(bring(vec![])).await.is_err());
    let c = t.changes(&a).await;
    assert!(c.files.iter().find(|f| f.path == "a.txt").unwrap().clash);
    // Nothing was brought in, so nothing is put back.
    assert_eq!(c.back, None);
}

#[tokio::test]
async fn two_who_change_the_same_are_told_of() {
    let mut t = T::new().await;
    t.write("same.txt", "one\n");
    t.write("x.txt", "x\n");
    let a = t.agent("Ada", true).await;
    let b = t.agent("Ben", true).await;
    t.does(&a, "echo ada > same.txt; echo ada > x.txt").await;
    t.does(&b, "cat same.txt > was; echo ben > same.txt").await;
    assert_eq!(t.copied(&b, "was").as_deref(), Some("one\n"), "they do not see each other's");
    let c = t.changes(&a).await;
    let others =
        |c: &CopyChanges, p: &str| c.files.iter().find(|f| f.path == p).unwrap().others.clone();
    assert_eq!((others(&c, "same.txt"), others(&c, "x.txt")), (vec!["Ben".to_owned()], vec![]));
    t.bring(&a, &["same.txt"]).await;
    // Now it is a clash for the other, who is brought up to date and settles it.
    let c = t.changes(&b).await;
    assert!(c.files.iter().find(|f| f.path == "same.txt").unwrap().clash);
    let call = Call::CopyRenew { session: t.s.clone(), agent: b.clone() };
    // Told of until it is settled.
    t.c.call(call.clone()).await.unwrap();
    let c = t.changes(&b).await;
    assert!(file(&c, "same.txt").unsettled && !file(&c, "same.txt").clash);
    let r = t.c.call(call).await.unwrap();
    assert_eq!((&r["clashes"], &r["taken"]), (&json!(["same.txt"]), &json!(0)));
    let say = r["say"].as_str().unwrap();
    assert!(say.contains("same.txt"), "{say}");
    let place = say.split("What the project has now is in ").nth(1).unwrap();
    let place = place.split(", under").next().unwrap().to_owned();
    t.does(&b, &format!("cat {place}/same.txt same.txt > both && mv both same.txt")).await;
    assert_eq!(t.copied(&b, "same.txt").as_deref(), Some("ada\nben\n"));
    let c = t.changes(&b).await;
    assert!(!c.files.iter().find(|f| f.path == "same.txt").unwrap().clash);
    let f = file(&c, "same.txt");
    assert!(!f.unsettled && f.diff.as_ref().unwrap().contains(" ada\n+ben\n"), "{f:?}");
    let call = Call::CopyRenew { session: t.s.clone(), agent: b.clone() };
    assert_eq!(t.c.call(call).await.unwrap()["clashes"], json!([]), "it is settled");
    t.bring(&b, &["same.txt"]).await;
    assert_eq!(t.file("same.txt").as_deref(), Some("ada\nben\n"));
    // What the folder has and only it changed is taken over.
    let r = t.c.call(Call::CopyRenew { session: t.s.clone(), agent: a.clone() }).await.unwrap();
    assert_eq!((&r["taken"], &r["say"]), (&json!(1), &Value::Null));
    assert_eq!(t.copied(&a, "same.txt").as_deref(), Some("ada\nben\n"));
}

/// What an agent may not read by the folder's rules is not in its copy; the rules themselves need
/// not be.
#[tokio::test]
async fn the_folders_rules_hold_in_a_copy() {
    let mut t = T::new().await;
    t.write("secret.txt", "SECRET");
    t.write("a.txt", "one");
    t.write(
        ".axiom/policy.toml",
        "version = 1\n[[rule]]\nid = 's'\ntool = 'read'\npaths = ['secret.txt']\ndecision = 'deny'\n",
    );
    t.write(".gitignore", ".axiom\n");
    let a = t.agent("Builder", true).await;
    // Made when it is first spoken to, with what there is then.
    t.write("b.txt", "two");
    let (o, _) = t.does(&a, "cat secret.txt > got; cat b.txt > saw; true").await;
    assert_eq!(o, Outcome::Completed);
    // Ignored, so it is not in the copy; it is the folder's that counts.
    assert_eq!(t.copied(&a, ".axiom/policy.toml"), None);
    assert_eq!(t.copied(&a, "secret.txt"), None, "what may not be read is not copied");
    assert_eq!(t.copied(&a, "got").as_deref(), Some(""));
    assert_eq!(t.copied(&a, "saw").as_deref(), Some("two"));
    assert_eq!(t.copied(&a, "a.txt").as_deref(), Some("one"));
}

#[tokio::test]
async fn what_stands_in_the_way_of_a_copy() {
    let mut t = T::new().await;
    t.write("a.txt", "one");
    let a = t.agent("Builder", true).await;
    // One that was begun and not ended.
    let half = t.copy_of(&a);
    std::fs::create_dir_all(&half).unwrap();
    std::fs::write(half.join("half"), "x").unwrap();
    t.does(&a, "true").await;
    assert!(t.copied(&a, "half").is_none() && t.copied(&a, "a.txt").is_some());
    // Its place is a link to elsewhere.
    let b = t.agent("Other", true).await;
    let elsewhere = t.f.dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("precious"), "x").unwrap();
    std::os::unix::fs::symlink(&elsewhere, t.copy_of(&b)).unwrap();
    let e = refused(t.tell(&b).await);
    assert!(!e.message.is_empty());
    assert!(elsewhere.join("precious").exists() && !elsewhere.join("a.txt").exists());
    assert!(t.heard(&b).is_empty(), "its program is not started");
    std::fs::remove_file(t.copy_of(&b)).unwrap();
    t.does(&b, "true").await;
    assert!(t.copied(&b, "a.txt").is_some());
    // It became a link after it was made.
    std::fs::rename(t.copy_of(&b), t.f.dir.path().join("moved")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, t.copy_of(&b)).unwrap();
    let call = Call::CopyChanges { session: t.s.clone(), agent: b.clone() };
    assert!(refused(t.c.call(call).await).message.contains("leads elsewhere"));
    assert!(t.tell(&b).await.is_err());
    assert!(t.remove(&b, true).await.is_err());
    assert!(elsewhere.join("precious").exists());
    // One that works in the folder has none.
    let c = t.agent("In it", false).await;
    let call = Call::CopyChanges { session: t.s.clone(), agent: c.clone() };
    assert!(refused(t.c.call(call).await).message.contains("in the folder itself"));
    // Thrown away by hand: the next time there is another.
    std::fs::remove_dir_all(t.copy_of(&a)).unwrap();
    assert!(!t.changes(&a).await.made);
    t.does(&a, "true").await;
    assert!(t.copied(&a, "a.txt").is_some());
}

/// While it works nothing is taken from under it.
#[tokio::test]
async fn a_copy_that_is_worked_in_stays() {
    let mut t = T::new().await;
    t.write("a.txt", "one");
    let script = acp(&[
        prompted(),
        json!({"until": {"method": "session/cancel"}}),
        json!({"say": {"jsonrpc": "2.0", "id": "$p/id", "result": {"stopReason": "cancelled"}}}),
    ]);
    let a = t.playing("Builder", true, &script).await;
    let run = RunId(t.tell(&a).await.unwrap()["run"].as_str().unwrap().into());
    t.at_work(&a).await;
    let e = t.remove(&a, true).await.unwrap_err();
    assert!(e.code == ErrorCode::Busy && e.message.contains("at work"), "{e:?}");
    let call = Call::CopyRenew { session: t.s.clone(), agent: a.clone() };
    let e = refused(t.c.call(call).await);
    assert!(e.code == ErrorCode::Busy && e.message.contains("at work"), "{e:?}");
    assert!(t.copied(&a, "a.txt").is_some());
    t.c.call(Call::Cancel { session: t.s.clone(), run }).await.unwrap();
    assert_eq!(t.ended().await.0, Outcome::Cancelled);
}

/// Axiom's own folder of what is known of copies, to be set back to what it was.
fn records(t: &T) -> PathBuf {
    t.f.paths.data.join("copies")
}
fn saved(d: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        match e.file_type().unwrap().is_dir() {
            true => out.extend(saved(&e.path())),
            false => out.push((e.path(), std::fs::read(e.path()).unwrap())),
        }
    }
    out
}
fn restore(t: &T, all: &[(PathBuf, Vec<u8>)]) {
    std::fs::remove_dir_all(records(t)).unwrap();
    for (p, b) in all {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
    }
}
fn record_of(all: &[(PathBuf, Vec<u8>)]) -> (usize, Value) {
    let n = all.iter().position(|f| f.0.extension().is_some_and(|e| e == "json")).unwrap();
    (n, serde_json::from_slice(&all[n].1).unwrap())
}

/// What ends half way is made good by what is known of it: nobody's work is taken for the folder's.
#[tokio::test]
async fn what_ended_half_way_is_recognised() {
    let mut t = T::new().await;
    for n in ["a.txt", "b.txt"] {
        t.write(n, "old\n");
    }
    let a = t.agent("Builder", true).await;
    t.does(&a, "echo agent > a.txt; echo agent > b.txt; echo n > n.txt").await;
    let first = saved(&records(&t));
    t.bring(&a, &["a.txt", "n.txt"]).await;
    let brought = saved(&records(&t));
    let back =
        |t: &T, id: String| Call::CopyBack { session: t.s.clone(), agent: a.clone(), back: id };

    // Put back, and the host is gone before it has said so.
    let id = t.changes(&a).await.back.unwrap().id;
    t.c.call(back(&t, id.clone())).await.unwrap();
    assert_eq!(t.file("a.txt").as_deref(), Some("old\n"));
    restore(&t, &brought);
    let c = t.changes(&a).await;
    assert_eq!(paths(&c), [("a.txt", "changed"), ("b.txt", "changed"), ("n.txt", "new")]);
    assert!(c.files.iter().all(|f| !f.clash) && c.back.is_none());
    assert_eq!(t.remove(&a, false).await.unwrap_err().code, ErrorCode::Busy);
    let call = Call::CopyRenew { session: t.s.clone(), agent: a.clone() };
    let r = t.c.call(call.clone()).await.unwrap();
    assert_eq!((&r["taken"], &r["clashes"]), (&json!(0), &json!([])), "{r}");
    assert_eq!(t.copied(&a, "a.txt").as_deref(), Some("agent\n"));
    assert_eq!(t.copied(&a, "n.txt").as_deref(), Some("n\n"));
    // Half of it, and then again.
    restore(&t, &brought);
    t.write("n.txt", "n\n");
    let r = t.c.call(back(&t, id)).await.unwrap();
    assert_eq!((&r["back"], &r["left"]), (&json!(["a.txt", "n.txt"]), &json!([])), "{r}");
    assert_eq!(t.file("n.txt"), None);

    // Brought in, and the host is gone before it has said so: as if it had, and it can be put back.
    t.bring(&a, &["a.txt", "n.txt"]).await;
    let mut half = saved(&records(&t));
    let (n, mut v) = record_of(&half);
    v["files"] = record_of(&first).1["files"].clone();
    half[n].1 = v.to_string().into_bytes();
    restore(&t, &half);
    let c = t.changes(&a).await;
    assert_eq!(paths(&c), [("b.txt", "changed")]);
    assert_eq!(c.back.as_ref().unwrap().files, 2);
    t.does(&a, "echo more >> a.txt").await;
    assert!(!file(&t.changes(&a).await, "a.txt").clash, "what was brought in is no clash");
    let id = c.back.unwrap().id;
    assert_eq!(t.c.call(back(&t, id)).await.unwrap()["left"], json!([]));
    assert_eq!((t.file("a.txt").as_deref(), t.file("n.txt")), (Some("old\n"), None));

    // On record, and nothing done yet.
    t.bring(&a, &["b.txt"]).await;
    let mut none = saved(&records(&t));
    let (n, mut v) = record_of(&none);
    v["files"] = record_of(&first).1["files"].clone();
    none[n].1 = v.to_string().into_bytes();
    t.write("b.txt", "old\n");
    restore(&t, &none);
    let c = t.changes(&a).await;
    assert!(!file(&c, "b.txt").clash && c.back.is_none(), "{c:?}");
    assert_eq!(t.bring(&a, &["b.txt"]).await["brought"], json!(["b.txt"]));
    // What is kept is of the last only.
    let dirs =
        std::fs::read_dir(records(&t)).unwrap().flatten().find(|e| e.path().is_dir()).unwrap();
    assert_eq!(std::fs::read_dir(dirs.path()).unwrap().count(), 1);
}

/// What was brought in is known of only as long as nothing else has happened to it.
#[tokio::test]
async fn what_changed_after_it_was_brought_in_is_a_persons() {
    let mut t = T::new().await;
    t.write("a.txt", "old\n");
    let a = t.agent("Builder", true).await;
    t.does(&a, "echo agent > a.txt").await;
    t.bring(&a, &["a.txt"]).await;
    // Neither what it was nor what it became: the person's.
    t.write("a.txt", "mine\n");
    t.does(&a, "echo more >> a.txt").await;
    let c = t.changes(&a).await;
    assert!(file(&c, "a.txt").clash);
    assert_eq!(t.bring(&a, &["a.txt"]).await["brought"], json!([]));
    assert_eq!(t.file("a.txt").as_deref(), Some("mine\n"));
    // Taken over since, and then as it was at first: still the person's, not the agent's.
    t.does(&a, "echo agent > a.txt").await;
    let renew = Call::CopyRenew { session: t.s.clone(), agent: a.clone() };
    t.c.call(renew.clone()).await.unwrap();
    assert_eq!(t.copied(&a, "a.txt").as_deref(), Some("mine\n"));
    t.write("a.txt", "old\n");
    assert_eq!(t.changes(&a).await.files, []);
    t.c.call(renew).await.unwrap();
    assert_eq!(t.copied(&a, "a.txt").as_deref(), Some("old\n"));
}

/// The same for bringing a copy up to date: what was taken over is not taken for the agent's.
#[tokio::test]
async fn what_was_taken_over_is_the_folders() {
    let mut t = T::new().await;
    for n in ["a.txt", "b.txt", "gone.txt"] {
        t.write(n, "one\n");
    }
    let a = t.agent("Builder", true).await;
    t.does(&a, "true").await;
    let first = saved(&records(&t));
    t.write("a.txt", "two\n");
    t.write("b.txt", "two\n");
    std::fs::remove_file(t.path("gone.txt")).unwrap();
    let call = Call::CopyRenew { session: t.s.clone(), agent: a.clone() };
    t.c.call(call.clone()).await.unwrap();
    // As it is while that goes on: what is to be taken over is on record, and one was not yet.
    let (_, done) = record_of(&saved(&records(&t)));
    let mut half = first.clone();
    let (n, mut v) = record_of(&half);
    v["taking"] =
        json!({"a.txt": done["files"]["a.txt"], "b.txt": done["files"]["b.txt"], "gone.txt": null});
    half[n].1 = v.to_string().into_bytes();
    std::fs::write(t.copy_of(&a).join("b.txt"), "one\n").unwrap();
    restore(&t, &half);
    // The person goes on meanwhile.
    t.write("a.txt", "three\n");
    t.write("gone.txt", "again\n");
    let c = t.changes(&a).await;
    assert_eq!(c.files, [], "nothing of it is the agent's");
    let r = t.c.call(call).await.unwrap();
    assert_eq!((&r["taken"], &r["clashes"], &r["left"]), (&json!(3), &json!([]), &json!([])));
    for (f, text) in [("a.txt", "three\n"), ("b.txt", "two\n"), ("gone.txt", "again\n")] {
        assert_eq!(t.copied(&a, f).as_deref(), Some(text), "{f}");
    }
}

/// What only it has is said, also where git does not look.
#[tokio::test]
async fn nothing_is_thrown_away_unsaid() {
    let mut t = T::new().await;
    t.write(".gitignore", "out/\n");
    t.write("a.txt", "one\n");
    let a = t.agent("Builder", true).await;
    t.does(&a, "mkdir out && echo work > out/notes").await;
    let c = t.changes(&a).await;
    assert_eq!((c.files.len(), c.ignored, c.whole), (0, 1, true));
    let e = t.remove(&a, false).await.unwrap_err();
    assert!(e.message.contains("are in it only"), "{}", e.message);
    assert!(t.copied(&a, "out/notes").is_some());
    t.remove(&a, true).await.unwrap();
    // Nor is the home folder copied into itself.
    let home = t.f.dir.path().join("home").to_str().unwrap().to_owned();
    let call = Call::SessionCreate { title: "H".into(), workspace: Some(home) };
    let h = SessionId(t.c.call(call).await.unwrap()["session"].as_str().unwrap().into());
    t.s = h;
    let b = t.agent("Home", true).await;
    let e = refused(t.tell(&b).await);
    assert!(e.message.contains("holds the copies themselves"), "{}", e.message);
    assert!(t.heard(&b).is_empty(), "its program is not started");
    let made = std::fs::read_dir(t.copy_of(&b)).map_or(0, Iterator::count);
    assert_eq!(made, 0, "nothing is copied");
}

/// Nothing of the agent writes any more when its copy is brought up to date: its program, which does
/// not end when it is asked to, and what that left running, have ended.
#[tokio::test]
async fn what_it_began_has_ended_first() {
    let mut t = T::new().await;
    t.write("a.txt", "one\n");
    let script = acp(&[prompted(), run_it(false), done(), json!({"hang": true})]);
    let a = t.playing("Builder", true, &script).await;
    // Ended by itself in time, whatever the host does.
    let command = "trap '' TERM; echo $$ > pid; i=0; \
                   while [ $i -lt 400 ]; do echo $i > tick; sleep 0.05; i=$((i+1)); done";
    t.does(&a, command).await;
    for _ in 0..200 {
        if t.copied(&a, "tick").is_some_and(|t| !t.is_empty()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // It goes on after its turn has ended.
    let first = t.copied(&a, "tick");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(first.is_some() && t.copied(&a, "tick") != first, "it writes");
    let call = Call::CopyRenew { session: t.s.clone(), agent: a.clone() };
    t.c.call(call).await.unwrap();
    let pid = t.copied(&a, "pid").unwrap();
    assert!(!alive(pid.trim()), "{pid}");
    let was = t.copied(&a, "tick");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(t.copied(&a, "tick"), was, "it writes no more");
}

/// Whether a process runs, and is more than what is left of one.
fn alive(pid: &str) -> bool {
    let o = std::process::Command::new("ps").args(["-o", "stat=", "-p", pid]).output().unwrap();
    o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().starts_with('Z')
}

/// A host that is asked to stop does not do so in the middle of it.
#[tokio::test]
async fn it_is_not_stopped_in_the_middle() {
    let mut t = T::new().await;
    t.write("a.txt", "old\n");
    let a = t.agent("Builder", true).await;
    t.does(&a, "echo agent > a.txt").await;
    let files: Vec<CopySeen> = t.changes(&a).await.files.into_iter().map(seen).collect();
    // What it puts on record first has to wait.
    let db = rusqlite::Connection::open(t.f.paths.journal()).unwrap();
    db.execute_batch("begin immediate").unwrap();
    let mut other = t.f.client().await;
    let (session, agent) = (t.s.clone(), a.clone());
    let bring = tokio::spawn(async move {
        let call = Call::CopyBring { session, agent, files };
        other.call(call).await
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!bring.is_finished());
    let e = refused(t.c.call(Call::Shutdown { force: false }).await);
    assert_eq!(e.code, ErrorCode::Busy);
    // Told to stop all the same, it ends this first.
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(t.f.paths.token().exists(), "it is there still");
    db.execute_batch("rollback").unwrap();
    for _ in 0..500 {
        if !t.f.paths.token().exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!t.f.paths.token().exists());
    assert_eq!(t.file("a.txt").as_deref(), Some("agent\n"));
    let _ = bring.await;
    let (_, v) = record_of(&saved(&records(&t)));
    assert_eq!(v["last"]["items"][0]["path"], "a.txt");
}

/// What only Axiom's own loop does in a copy: it is told of it, its tools and sandbox are held to it,
/// and telling another agent is judged by where each works. A harness is told nothing of it and is
/// not held to it (decision 0014), and telling a harness's agent is always asked about. These go
/// with the loop (decision 0023).
mod with_the_loop {
    use super::apart::T;
    use super::server::*;
    use super::*;

    #[tokio::test]
    async fn it_is_told_of_its_copy_and_cannot_leave_it() {
        let mut t = T::new(vec![]).await;
        t.write("a.txt", "one\n");
        let a = t.agent("Builder", Access::Work, true).await;
        t.does(&a, "true").await;
        assert!(t.server.requests()[0].to_string().contains("a copy of the project's folder"));
        // It cannot reach the folder by itself.
        let there = t.path("evil");
        t.does(
            &a,
            &format!("echo x > {0}; cat {1} > stolen", there.display(), t.path("a.txt").display()),
        )
        .await;
        assert!(!there.exists());
        assert_eq!(t.copied(&a, "stolen").unwrap_or_default(), "");
    }

    #[tokio::test]
    async fn its_tools_keep_the_folders_rules_in_a_copy() {
        let mut t = T::new(vec![]).await;
        t.write("secret.txt", "SECRET");
        t.write("a.txt", "one");
        t.write(
            ".axiom/policy.toml",
            "version = 1\n[[rule]]\nid = 's'\ntool = 'read'\npaths = ['secret.txt']\ndecision = 'deny'\n\
             [[rule]]\nid = 'w'\ntool = 'write'\npaths = ['a.txt']\ndecision = 'deny'\n",
        );
        t.write(".gitignore", ".axiom\n");
        let a = t.agent("Builder", Access::Work, true).await;
        t.write("b.txt", "two");
        let write = |p: &str| json!({"path": p, "content": "agent"}).to_string();
        t.server.add(calls(&[
            ("c1", "read", r#"{"path":"a.txt"}"#),
            ("c2", "read", r#"{"path":"b.txt"}"#),
        ]));
        t.server.add(calls(&[
            ("c3", "write", &write("a.txt")),
            ("c4", "write", &write("b.txt")),
            ("c5", "shell", r#"{"command":"cat secret.txt > got; true"}"#),
        ]));
        t.server.add(text(&["done"]));
        t.tell(&a).await.unwrap();
        assert_eq!(t.ended().await.0, Outcome::Completed);
        assert_eq!(t.copied(&a, "got").as_deref(), Some(""));
        assert_eq!(t.copied(&a, "a.txt").as_deref(), Some("one"));
        assert_eq!(t.copied(&a, "b.txt").as_deref(), Some("agent"));
    }

    /// Who works in a copy does not get the folder changed by telling one who does not.
    #[tokio::test]
    async fn telling_one_that_works_in_the_folder_is_asked_about() {
        let mut t = T::new(vec![]).await;
        t.write("a.txt", "one");
        let a = t.agent("Apart", Access::Work, true).await;
        t.agent("Inside", Access::Work, false).await;
        t.agent("Looks", Access::Read, false).await;
        t.agent("Also", Access::Work, true).await;
        for (name, asks) in [("Inside", true), ("Looks", false), ("Also", false)] {
            let args = json!({"do": "tell", "name": name, "text": "do it"}).to_string();
            t.server.add(calls(&[("c1", "agent", &args)]));
            for _ in 0..4 {
                t.server.add(text(&["done"]));
            }
            t.tell(&a).await.unwrap();
            let mut asked = false;
            let (mut runs, mut begun) = (0, false);
            loop {
                let m = t.c.next_within(LONG).await.unwrap().expect("more");
                let Message::Events { events, .. } = m else { continue };
                for e in events {
                    match e.body {
                        Body::RequestOpened { request, digest, scope, .. } => {
                            asked = true;
                            assert!(scope.contains(name), "{scope}");
                            let session = t.s.clone();
                            let answer = Answer::Deny;
                            t.c.call(Call::Answer {
                                session,
                                request,
                                answer,
                                digest,
                                words: None,
                            })
                            .await
                            .unwrap();
                        }
                        Body::RunStarted { .. } => (runs, begun) = (runs + 1, true),
                        Body::RunEnded { .. } => runs -= 1,
                        _ => {}
                    }
                }
                if begun && runs == 0 {
                    break;
                }
            }
            assert_eq!(asked, asks, "{name}");
            quiet(&mut t.c).await;
            t.server.clear();
        }
    }
}
