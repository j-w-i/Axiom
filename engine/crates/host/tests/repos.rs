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

pub fn git(dir: &Path, args: &[&str]) {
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
        let call = Call::Prompt {
            session,
            agent,
            text: text.into(),
            key: None,
            when: None,
            with: Vec::new(),
        };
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
    // Which its person opened by another name.
    let link = t.f.dir.path().join("link");
    std::os::unix::fs::symlink(&t.w, &link).unwrap();
    let other = T::session(&mut t.c, &link.join("sub")).await;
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

impl T {
    async fn switch(&mut self, branch: &str) -> Result<Value, axiom_host::client::ClientError> {
        self.to(branch, false, None).await
    }
    async fn to(
        &mut self,
        branch: &str,
        create: bool,
        from: Option<&str>,
    ) -> Result<Value, axiom_host::client::ClientError> {
        let call = Call::GitSwitch {
            session: self.s.clone(),
            repository: None,
            branch: branch.into(),
            create,
            from: from.map(String::from),
        };
        self.c.call(call).await
    }
    async fn branches(&mut self) -> Vec<axiom_proto::git::Branch> {
        let call = Call::GitBranches { session: self.s.clone(), repository: None };
        serde_json::from_value(self.c.call(call).await.unwrap()).unwrap()
    }
    fn a(&self) -> String {
        std::fs::read_to_string(self.w.join("a.txt")).unwrap()
    }
}

#[tokio::test]
async fn another_branch_is_out_and_nothing_is_lost_by_it() {
    let mut t = T::new().await;
    let w = t.w.clone();
    git(&w, &["switch", "-q", "-c", "side#1"]);
    std::fs::write(w.join("a.txt"), "side\n").unwrap();
    git(&w, &["commit", "-q", "-am", "side"]);
    git(&w, &["switch", "-q", "main"]);
    let v = t.switch("side#1").await.unwrap();
    assert_eq!((v["branch"].as_str(), t.branch().as_str()), (Some("side#1"), "side#1"));
    assert_eq!(t.a(), "side\n");
    // What is not committed is kept where the two are the same, and refuses it where not.
    std::fs::write(w.join("b.txt"), "mine\n").unwrap();
    t.switch("main").await.unwrap();
    assert_eq!((t.a().as_str(), w.join("b.txt").exists()), ("one\n", true));
    std::fs::write(w.join("a.txt"), "mine\n").unwrap();
    let no = refused(t.switch("side#1").await);
    assert!(no.message.contains("in a.txt would be lost: commit it first"), "{no:?}");
    assert_eq!((t.branch().as_str(), t.a().as_str()), ("main", "mine\n"));
    // A new one, from what is out: the change goes along.
    let v = t.to("mine/new", true, None).await.unwrap();
    assert_eq!(v["said"], "mine/new is new, from what was out");
    assert_eq!((t.branch().as_str(), t.a().as_str()), ("mine/new", "mine\n"));
    git(&w, &["commit", "-q", "-am", "mine"]);
    t.to("from-side", true, Some("main")).await.unwrap();
    assert_eq!(t.a(), "one\n");
    // Names are names.
    for bad in ["-f", "--orphan=x", "", "nothere", "@{-1}", "-", "a\nb", "main~0", "HEAD"] {
        assert!(t.switch(bad).await.is_err(), "{bad:?}");
    }
    for bad in ["-f", "a b", "x@{1}", "main", "a..b", "HEAD"] {
        assert!(t.to(bad, true, None).await.is_err(), "{bad:?}");
    }
    assert!(t.to("ok", true, Some("--force")).await.is_err());
    assert_eq!(t.branch(), "from-side");
    // What would change a protected name is refused before anything does.
    std::fs::create_dir(w.join(".vscode")).unwrap();
    std::fs::write(w.join(".vscode/tasks.json"), "{}").unwrap();
    git(&w, &["switch", "-q", "-c", "tasks"]);
    git(&w, &["add", ".vscode"]);
    git(&w, &["commit", "-q", "-m", "tasks"]);
    let no = refused(t.switch("main").await);
    assert!(no.message.contains(".vscode/tasks.json"), "{no:?}");
    assert!(w.join(".vscode/tasks.json").exists());
    let log =
        t.c.call(Call::Audit { after: 0, limit: 100, session: None, before: None })
            .await
            .unwrap()
            .to_string();
    assert!(log.contains("switch to a new branch mine/new in "), "{log}");
}

#[tokio::test]
async fn a_remotes_branch_is_fetched_and_taken_and_an_agent_at_work_keeps_its_own() {
    let mut t = T::new().await;
    let other = t.f.dir.path().join("other");
    let bare = t.f.dir.path().join("remote.git");
    git(t.f.dir.path(), &["clone", "-q", bare.to_str().unwrap(), other.to_str().unwrap()]);
    git(&other, &["switch", "-q", "-c", "team/theirs"]);
    std::fs::write(other.join("a.txt"), "theirs\n").unwrap();
    git(&other, &["commit", "-q", "-am", "theirs"]);
    git(&other, &["push", "-q", "origin", "team/theirs"]);
    assert!(refused(t.switch("origin/team/theirs").await).message.contains("no branch"));
    let head = out(&t.w, &["rev-parse", "HEAD"]);
    let fetch = Call::GitFetch { session: t.s.clone(), repository: None };
    t.c.call(fetch).await.unwrap();
    assert_eq!((out(&t.w, &["rev-parse", "HEAD"]), t.a()), (head, "one\n".into()), "only asked");
    let theirs = |b: &&axiom_proto::git::Branch| b.name == "origin/team/theirs" && b.remote;
    assert!(t.branches().await.iter().any(|b| theirs(&b)));
    // Not under an agent at work.
    let s = t.s.clone();
    let a = t.agent(&s).await;
    t.begins(&s, &a, "work").await;
    let no = refused(t.switch("origin/team/theirs").await);
    assert_eq!(
        no.message,
        "Builder at work in this folder: wait until the work is done, or stop it first"
    );
    t.ends().await;
    let config = std::fs::read(t.w.join(".git/config")).unwrap();
    let v = t.switch("origin/team/theirs").await.unwrap();
    assert_eq!(v["branch"], "team/theirs");
    assert_eq!((t.branch().as_str(), t.a().as_str()), ("team/theirs", "theirs\n"));
    assert_eq!(std::fs::read(t.w.join(".git/config")).unwrap(), config);
    // It follows where it came from, though the configuration does not say so.
    let call = Call::Changes { session: s.clone(), repository: None, against: None, base: false };
    let c: Changes = serde_json::from_value(t.c.call(call).await.unwrap()).unwrap();
    assert_eq!((c.upstream.as_deref(), c.ahead), (Some("origin/team/theirs"), Some(0)));
    // Again by the remote's name: the one that is here.
    t.switch("main").await.unwrap();
    let v = t.switch("origin/team/theirs").await.unwrap();
    assert_eq!(v["said"], "team/theirs was here already, and is out");
    t.begins(&s, &a, "more").await;
    assert!(t.heard().contains("the branch team/theirs is out now"));
    t.ends().await;
}

/// Who is spoken to while git changes the files begins after it, and knows of it.
#[tokio::test]
async fn a_run_begins_only_when_git_is_done() {
    let mut t = T::new().await;
    let s = t.s.clone();
    let a = t.agent(&s).await;
    t.begins(&s, &a, "first words").await;
    t.ends().await;
    git(&t.w, &["switch", "-q", "-c", "slow"]);
    std::fs::write(t.w.join("b.slow"), "b\n").unwrap();
    git(&t.w, &["add", "-A"]);
    git(&t.w, &["commit", "-q", "-m", "slow"]);
    git(&t.w, &["switch", "-q", "main"]);
    // What writes this file takes its time.
    std::fs::create_dir_all(t.w.join(".git/info")).unwrap();
    std::fs::write(t.w.join(".git/info/attributes"), "*.slow filter=slow\n").unwrap();
    git(&t.w, &["config", "filter.slow.smudge", "sleep 2; cat"]);
    let mut other = t.f.client().await;
    let call = Call::GitSwitch {
        session: s.clone(),
        repository: None,
        branch: "slow".into(),
        create: false,
        from: None,
    };
    let switch = tokio::spawn(async move { other.call(call).await });
    let lock = t.w.join(".git/index.lock");
    for _ in 0..500 {
        if lock.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(lock.exists(), "git is at it");
    t.begins(&s, &a, "second words").await;
    assert_eq!(std::fs::read_to_string(t.w.join("b.slow")).unwrap(), "b\n");
    let last = t.heard().lines().last().unwrap().to_owned();
    assert!(last.contains("the branch slow is out now"), "{last}");
    switch.await.unwrap().unwrap();
    t.ends().await;
}
