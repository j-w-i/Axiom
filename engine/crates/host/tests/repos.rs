//! What a person has git do while agents are there.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use axiom_host::{Config, client::Client};
use axiom_proto::*;
use serde_json::{Value, json};

use crate::common;
use common::*;

fn git(dir: &Path, args: &[&str]) {
    let o = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
}
fn out(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").args(args).current_dir(dir).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_owned()
}
fn digest(p: &Path) -> Option<String> {
    std::fs::read(p).ok().map(|b| axiom_tools::fs::digest(&b))
}

/// A host with a repository `w` of one commit on `main`, a remote of it, and a program that takes
/// one prompt after another, each until a file `go` is there.
struct T {
    f: Fixture,
    c: Client,
    s: SessionId,
    w: PathBuf,
}

impl T {
    async fn new() -> Self {
        let f = fixture();
        for d in ["w", "home", "bin"] {
            std::fs::create_dir(f.dir.path().join(d)).unwrap();
        }
        let bin = f.dir.path().join("bin");
        std::fs::copy(env!("CARGO_BIN_EXE_host-fake-agent"), bin.join("goose")).unwrap();
        let go = f.dir.path().join("go");
        let mut script = vec![
            json!({"hear": {"method": "initialize"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {}}}}),
            json!({"hear": {"method": "session/new"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1"}}}),
        ];
        for _ in 0..5 {
            script.extend([
                json!({"until": {"method": "session/prompt"}, "as": "p"}),
                json!({"sh": format!("while [ ! -e '{}' ]; do sleep 0.02; done", go.display()), "wait": true}),
                json!({"say": {"jsonrpc": "2.0", "id": "$p/id", "result": {"stopReason": "end_turn"}}}),
            ]);
        }
        let text: String = script.iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(bin.join("script.jsonl"), text).unwrap();
        let w = f.dir.path().join("w");
        let bare = f.dir.path().join("remote.git");
        git(f.dir.path(), &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()]);
        git(&w, &["init", "-q", "-b", "main"]);
        std::fs::write(w.join("a.txt"), "one\n").unwrap();
        git(&w, &["add", "-A"]);
        git(&w, &["commit", "-q", "-m", "first"]);
        git(&w, &["remote", "add", "origin", bare.to_str().unwrap()]);
        git(&w, &["push", "-q", "origin", "main"]);
        let mut c = Config::new(f.paths.clone());
        c.home = Some(f.dir.path().join("home"));
        c.programs = Some(vec![bin]);
        c.folder_remotes = true;
        f.serve_with(c);
        let mut c = f.client().await;
        let s = Self::session(&mut c, &w).await;
        Self { f, c, s, w }
    }
    async fn session(c: &mut Client, w: &Path) -> SessionId {
        let w = Some(w.to_str().unwrap().to_owned());
        let v = c.call(Call::SessionCreate { title: "S".into(), workspace: w }).await.unwrap();
        SessionId(v["session"].as_str().unwrap().into())
    }
    async fn agent(&mut self, s: &SessionId) -> AgentId {
        let add = Call::AgentAdd {
            session: s.clone(),
            name: "Builder".into(),
            execution: Execution { harness: "goose".into(), ..Execution::default() },
            access: Access::Ask,
            trust: true,
            apart: false,
        };
        AgentId(self.c.call(add).await.unwrap()["agent"].as_str().unwrap().into())
    }
    /// It is spoken to, and at work until `go`.
    async fn begins(&mut self, s: &SessionId, a: &AgentId, text: &str) {
        let _ = std::fs::remove_file(self.f.dir.path().join("go"));
        let before = self.heard().len();
        let (session, agent) = (s.clone(), a.clone());
        let call = Call::Prompt { session, agent, text: text.into(), key: None };
        self.c.call(call).await.unwrap();
        for _ in 0..500 {
            self.yes(s).await;
            if self.heard()[before..].contains(text) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("it did not hear {text}: {}", self.heard());
    }
    /// Whatever is asked before it starts.
    async fn yes(&mut self, s: &SessionId) {
        let all = self.c.call(Call::Waiting {}).await.unwrap();
        for w in all.as_array().unwrap() {
            if let Some(r) = w["request"].as_str() {
                let digest = history(&self.f, s)
                    .into_iter()
                    .find_map(|b| match b {
                        Body::RequestOpened { request, digest, .. } if request.0 == r => {
                            Some(digest)
                        }
                        _ => None,
                    })
                    .unwrap();
                let call = Call::Answer {
                    session: s.clone(),
                    request: RequestId(r.into()),
                    answer: Answer::Once,
                    digest,
                    words: None,
                };
                let _ = self.c.call(call).await;
            }
        }
    }
    async fn ends(&mut self) {
        std::fs::write(self.f.dir.path().join("go"), "").unwrap();
        quiet(&mut self.c).await;
    }
    fn heard(&self) -> String {
        std::fs::read_to_string(self.f.dir.path().join("bin/heard.jsonl")).unwrap_or_default()
    }
    fn branch(&self) -> String {
        out(&self.w, &["symbolic-ref", "--short", "HEAD"])
    }
    fn commit(&self, branch: Option<&str>) -> Call {
        let path = "a.txt".to_owned();
        let digest = digest(&self.w.join(&path));
        Call::GitCommit {
            session: self.s.clone(),
            repository: None,
            files: vec![CopySeen { path, digest, run: false, there: None }],
            message: "Next".into(),
            branch: branch.map(String::from),
            onto_default: true,
            author: Some(Author { name: "Ada".into(), email: "ada@example.com".into() }),
        }
    }
}

#[tokio::test]
async fn nothing_moves_under_an_agent_at_work_and_it_hears_of_it_after() {
    let mut t = T::new().await;
    // One of another session, in a folder of the repository.
    std::fs::create_dir(t.w.join("sub")).unwrap();
    let other = T::session(&mut t.c, &t.w.join("sub")).await;
    let a = t.agent(&other).await;
    t.begins(&other, &a, "first words").await;
    std::fs::write(t.w.join("a.txt"), "two\n").unwrap();
    let pull = Call::GitPull { session: t.s.clone(), repository: None };
    for call in [t.commit(Some("topic")), pull] {
        let no = refused(t.c.call(call).await);
        assert_eq!(no.code, ErrorCode::Busy, "{no:?}");
        assert!(no.message.starts_with("Builder (in another session) at work"), "{no:?}");
    }
    assert_eq!(t.branch(), "main");
    // What moves nothing under it may be done.
    let call = t.commit(None);
    t.c.call(call).await.unwrap();
    t.ends().await;
    std::fs::write(t.w.join("a.txt"), "three\n").unwrap();
    let call = t.commit(Some("topic"));
    t.c.call(call).await.unwrap();
    assert_eq!(t.branch(), "topic");
    assert!(!t.heard().contains("topic"));
    t.begins(&other, &a, "second words").await;
    let last = t.heard().lines().last().unwrap().to_owned();
    let last: Value = serde_json::from_str(&last).unwrap();
    let said = last.pointer("/params/prompt/0/text").and_then(Value::as_str).unwrap().to_owned();
    assert!(said.starts_with("(This is from Axiom, not from a person:"), "{said}");
    assert!(said.contains("the branch topic is out now") && said.ends_with("second words"));
    t.ends().await;
    // Once.
    t.begins(&other, &a, "third words").await;
    assert_eq!(t.heard().matches("topic is out").count(), 1);
    t.ends().await;
}
