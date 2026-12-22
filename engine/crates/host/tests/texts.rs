//! The client for short texts (decision 0023), and the commit message it suggests (W-43): through the
//! real host, with a server of models on this computer that keeps what it is sent.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

use axiom_host::{Config, client::Client, connections::MemoryVault};
use axiom_proto::*;
use serde_json::{Value, json};

use crate::common;
use common::*;

const KEY: &str = "sk-texts-canary-5521";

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

/// How the server answers what it was sent: a status, and the body.
type Answers = dyn Fn(&str) -> (u16, String) + Send + Sync;

/// A server of models on this computer, of OpenAI's protocol, that keeps every request it is sent.
struct Server {
    url: String,
    heard: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Server {
    async fn start(answers: Arc<Answers>) -> Self {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", l.local_addr().unwrap());
        let heard = Arc::new(Mutex::new(Vec::new()));
        let h = heard.clone();
        let task = tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                let (h, answers) = (h.clone(), answers.clone());
                tokio::spawn(async move {
                    let (mut b, mut got) = ([0u8; 8192], Vec::new());
                    let head_end = loop {
                        if let Some(i) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                            break i + 4;
                        }
                        match c.read(&mut b).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => got.extend_from_slice(&b[..n]),
                        }
                    };
                    let head = String::from_utf8_lossy(&got[..head_end]).to_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .map_or(0, |n| n.trim().parse().unwrap());
                    while got.len() < head_end + length {
                        match c.read(&mut b).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => got.extend_from_slice(&b[..n]),
                        }
                    }
                    let all = String::from_utf8_lossy(&got).into_owned();
                    h.lock().unwrap().push(all.clone());
                    let (status, body) = answers(&all);
                    let kind = if status == 200 { "text/event-stream" } else { "application/json" };
                    let head = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = c.write_all(head.as_bytes()).await;
                    let _ = c.write_all(body.as_bytes()).await;
                });
            }
        });
        Self { url, heard, task }
    }
    /// Answers with these words, and a call of a tool after them.
    async fn saying(words: &str) -> Self {
        let words = words.to_owned();
        Self::start(Arc::new(move |_: &str| (200, stream(&words, true)))).await
    }
    fn heard(&self) -> Vec<String> {
        self.heard.lock().unwrap().clone()
    }
    /// The body of each request, as JSON.
    fn bodies(&self) -> Vec<Value> {
        let of = |r: &String| serde_json::from_str(r.split_once("\r\n\r\n").unwrap().1).unwrap();
        self.heard().iter().map(of).collect()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// An answer in OpenAI's Chat Completions stream: `words`, then, if `tool`, a call of a tool.
fn stream(words: &str, tool: bool) -> String {
    let chunk = |delta: Value, finish: Value| {
        let c = json!({"id": "x", "object": "chat.completion.chunk", "model": "m1",
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
        format!("data: {c}\n\n")
    };
    let mut s = chunk(json!({"role": "assistant", "content": words}), Value::Null);
    if tool {
        let call = json!([{"index": 0, "id": "t1", "type": "function",
            "function": {"name": "shell", "arguments": "{\"command\":\"git commit -am x\"}"}}]);
        s += &chunk(json!({"tool_calls": call}), Value::Null);
    }
    s += &chunk(json!({}), json!(if tool { "tool_calls" } else { "stop" }));
    s + "data: [DONE]\n\n"
}

struct T {
    f: Fixture,
    c: Client,
    s: SessionId,
    vault: Arc<MemoryVault>,
}
impl T {
    async fn new() -> Self {
        let f = fixture();
        for d in ["w", "home"] {
            std::fs::create_dir(f.dir.path().join(d)).unwrap();
        }
        let vault = Arc::new(MemoryVault::default());
        let mut c = Self::host(&f, &vault).await;
        let w = Some(f.dir.path().join("w").to_str().unwrap().to_owned());
        let v = c.call(Call::SessionCreate { title: "S".into(), workspace: w }).await.unwrap();
        let s = SessionId(v["session"].as_str().unwrap().into());
        Self { f, c, s, vault }
    }
    async fn host(f: &Fixture, vault: &Arc<MemoryVault>) -> Client {
        let mut c = Config::new(f.paths.clone());
        c.home = Some(f.dir.path().join("home"));
        // What is in the system's store stays over a restart, as it does there.
        c.vault = vault.clone();
        f.serve_with(c);
        f.client().await
    }
    async fn restart(&mut self) {
        self.c.call(Call::Shutdown { force: true }).await.unwrap();
        for _ in 0..1000 {
            if !self.f.paths.token().exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.c = Self::host(&self.f, &self.vault).await;
    }
    fn w(&self) -> PathBuf {
        self.f.dir.path().join("w")
    }
    async fn account(&mut self, provider: &str, url: Option<&str>, key: Option<&str>) -> String {
        let call = Call::ConnectionAdd {
            name: "On my desk".into(),
            provider: provider.into(),
            url: url.map(str::to_owned),
            secret: key.map(|k| SecretText(k.into())),
        };
        self.c.call(call).await.unwrap()["connection"].as_str().unwrap().to_owned()
    }
    async fn choose(&mut self, c: &str, model: &str) -> Result<Value, WireError> {
        let call = Call::TextsChoose { connection: c.into(), model: model.into() };
        self.c.call(call).await.map_err(|e| refused(Err(e)))
    }
    async fn chosen(&mut self) -> Value {
        self.c.call(Call::TextsChosen {}).await.unwrap()
    }
    fn seen(&self, p: &str) -> CopySeen {
        let digest = std::fs::read(self.w().join(p)).ok().map(|b| axiom_tools::fs::digest(&b));
        CopySeen { path: p.into(), digest, run: false, there: None }
    }
    fn message(&self, files: &[&str]) -> Call {
        Call::GitMessage {
            session: self.s.clone(),
            repository: None,
            files: files.iter().map(|p| self.seen(p)).collect(),
        }
    }
    /// What has changed, and whether it is kept from models, by path.
    async fn kept(&mut self, repository: Option<&str>) -> Vec<(String, bool)> {
        let call = Call::Changes {
            session: self.s.clone(),
            repository: repository.map(str::to_owned),
            against: None,
            base: false,
        };
        let c: Changes = serde_json::from_value(self.c.call(call).await.unwrap()).unwrap();
        let mut all: Vec<_> = c.files.into_iter().map(|f| (f.path, f.kept.is_some())).collect();
        all.sort();
        all
    }
    async fn suggest(&mut self, files: &[&str]) -> Result<Suggested, WireError> {
        let call = self.message(files);
        match self.c.call(call).await {
            Ok(v) => Ok(serde_json::from_value(v).unwrap()),
            Err(e) => Err(refused(Err(e))),
        }
    }
    /// A repository with three commits, and a change.
    fn repository(&self) {
        let w = self.w();
        git(&w, &["init", "-q", "-b", "main"]);
        for (file, subject) in [("a.txt", "Add one"), ("b.txt", "Fix two"), ("c.txt", "Name three")]
        {
            std::fs::write(w.join(file), format!("{subject}\n")).unwrap();
            git(&w, &["add", "-A"]);
            git(&w, &["commit", "-q", "-m", subject]);
        }
    }
    async fn audit(&mut self) -> Vec<String> {
        let v = self
            .c
            .call(Call::Audit { after: 0, limit: 200, session: None, before: None })
            .await
            .unwrap();
        let all: Vec<axiom_policy::audit::Entry> = serde_json::from_value(v).unwrap();
        all.into_iter().filter(|e| e.tool == "texts").map(|e| e.subject).collect()
    }
    async fn limit(&mut self, what: &str) -> u64 {
        let all: Vec<Limit> =
            serde_json::from_value(self.c.call(Call::Limits {}).await.unwrap()).unwrap();
        all.into_iter().find(|l| l.what.contains(what)).and_then(|l| l.most).unwrap()
    }
}

#[tokio::test]
async fn it_is_off_until_chosen_and_the_choice_is_kept() {
    let mut t = T::new().await;
    t.repository();
    std::fs::write(t.w().join("a.txt"), "Add one\nmore\n").unwrap();
    let server = Server::saying("Say more").await;
    assert_eq!(t.chosen().await, Value::Null);
    let e = t.suggest(&["a.txt"]).await.unwrap_err();
    assert!(e.message.contains("no model writes short texts"), "{e:?}");
    let c = t.account("openai-compatible", Some(&server.url), None).await;
    // What could not be asked is not chosen.
    let long = "m".repeat(501);
    for model in ["", "a\nb", long.as_str()] {
        let e = t.choose(&c, model).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::BadRequest, "{model:?}");
    }
    assert_eq!(t.choose("c_none", "m1").await.unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(t.chosen().await, Value::Null);
    let chosen = t.choose(&c, "m1").await.unwrap();
    let is = TextsModel {
        connection: c.clone(),
        name: "On my desk".into(),
        provider: "openai-compatible".into(),
        url: Some(server.url.clone()),
        model: "m1".into(),
    };
    assert_eq!(serde_json::from_value::<TextsModel>(chosen).unwrap(), is);
    t.restart().await;
    assert_eq!(serde_json::from_value::<TextsModel>(t.chosen().await).unwrap(), is);
    assert_eq!(t.suggest(&["a.txt"]).await.unwrap().message, "Say more");
    assert!(server.heard().len() == 1, "nobody was asked before it was chosen");
    t.c.call(Call::TextsOff {}).await.unwrap();
    assert_eq!(t.chosen().await, Value::Null);
    t.restart().await;
    assert_eq!(t.chosen().await, Value::Null);
    assert!(t.suggest(&["a.txt"]).await.unwrap_err().message.contains("no model"));
    assert_eq!(server.heard().len(), 1);
}

/// A plan's account, or a program's own, is never what writes them (decision 0023, 0007).
#[tokio::test]
async fn a_plan_or_a_programs_own_account_is_refused_in_words() {
    let f = fixture();
    std::fs::create_dir_all(&f.paths.data).unwrap();
    let kept = r#"[{"id":"c_plan","name":"me@example.com","provider":"chatgpt","secret":true,
        "account":{"client":"app_1","subject":"s","email":"me@example.com"}}]"#;
    std::fs::write(f.paths.data.join("connections.json"), kept).unwrap();
    for d in ["w", "home"] {
        std::fs::create_dir(f.dir.path().join(d)).unwrap();
    }
    let vault = Arc::new(MemoryVault::default());
    use axiom_host::connections::Vault;
    vault.put("c_plan", &axiom_host::connections::Text::new(KEY.to_owned())).unwrap();
    let c = T::host(&f, &vault).await;
    let mut t = T { f, c, s: SessionId::new(), vault };
    let e = t.choose("c_plan", "gpt-6").await.unwrap_err();
    assert!(e.message.contains("does not sign in with ChatGPT"), "{e:?}");
    assert!(!e.message.contains(KEY));
    let own = t.account("claude-code", None, None).await;
    let e = t.choose(&own, "opus").await.unwrap_err();
    assert!(e.message.contains("signs in by itself"), "{e:?}");
    assert_eq!(t.chosen().await, Value::Null);
    assert!(!t.f.paths.data.join("texts.json").exists());
}

#[tokio::test]
async fn one_request_with_no_tools_and_an_answer_that_says_where_it_went() {
    let mut t = T::new().await;
    t.repository();
    let w = t.w();
    std::fs::write(w.join("a.txt"), "Add one\nand a parser\n").unwrap();
    std::fs::write(w.join("new.txt"), "fresh words\n").unwrap();
    std::fs::write(w.join("c.txt"), "not chosen\n").unwrap();
    std::fs::remove_file(w.join("b.txt")).unwrap();
    let server = Server::saying("```\nAdd a parser\n\nIt reads more.\n```").await;
    let c = t.account("openai-compatible", Some(&server.url), None).await;
    let to: TextsModel = serde_json::from_value(t.choose(&c, "m1").await.unwrap()).unwrap();
    let before = (out(&w, &["rev-parse", "HEAD"]), out(&w, &["status", "--porcelain"]));
    let got = t.suggest(&["a.txt", "new.txt", "b.txt"]).await.unwrap();
    assert_eq!(got.message, "Add a parser\n\nIt reads more.", "the call of a tool is not taken");
    assert_eq!((got.to, got.whole, got.left), (to, true, vec![]));
    // Once, without tools, the diff of what was chosen and the subjects.
    let bodies = server.bodies();
    assert_eq!(bodies.len(), 1, "one request, and no other after the call of a tool");
    let b = &bodies[0];
    assert_eq!(b["model"], "m1");
    assert!(b.get("tools").is_none_or(|t| t.as_array().is_some_and(Vec::is_empty)), "{b}");
    assert!(b.get("tool_choice").is_none(), "{b}");
    let sent = b.to_string();
    for part in ["+and a parser", "+fresh words", "-Fix two", "Add one", "Name three"] {
        assert!(sent.contains(part), "{part}: {sent}");
    }
    assert!(!sent.contains("not chosen"), "{sent}");
    let subjects = sent.find("- Name three").unwrap();
    assert!(subjects < sent.find("- Fix two").unwrap(), "newest first");
    assert!(b["max_tokens"].as_u64().or(b["max_completion_tokens"].as_u64()).is_some(), "{b}");
    // Nothing was committed or changed.
    assert_eq!((out(&w, &["rev-parse", "HEAD"]), out(&w, &["status", "--porcelain"])), before);
    // It is on record, with where it went, before it was sent.
    let log = t.audit().await;
    assert_eq!(log.len(), 1);
    assert!(log[0].contains("a.txt, new.txt, b.txt") && log[0].contains("On my desk"), "{log:?}");
    assert!(log[0].contains("m1"), "{log:?}");
    // What has changed since it was seen is not sent.
    let stale = t.message(&["a.txt"]);
    std::fs::write(w.join("a.txt"), "other\n").unwrap();
    let e = refused(t.c.call(stale).await);
    assert!(e.message.contains("changed since you saw it"), "{e:?}");
    // What has not changed is no change to write of.
    let e = t.suggest(&["c.txt"]).await;
    assert!(e.is_ok());
    git(&w, &["checkout", "-q", "--", "c.txt"]);
    let e = t.suggest(&["c.txt"]).await.unwrap_err();
    assert!(e.message.contains("nothing of what you chose has changed"), "{e:?}");
    assert_eq!(server.heard().len(), 2);
}

#[tokio::test]
async fn what_is_sent_is_bounded() {
    let mut t = T::new().await;
    t.repository();
    let most = t.limit("The diff a commit message is written from").await as usize;
    assert!(t.limit("Subjects of the last commits").await > 0);
    let w = t.w();
    std::fs::write(w.join("a.txt"), "a line that is long enough to be counted\n".repeat(10_000))
        .unwrap();
    std::fs::write(w.join("new.txt"), "x\n".repeat(1000)).unwrap();
    let server = Server::saying("Grow a").await;
    let c = t.account("openai-compatible", Some(&server.url), None).await;
    t.choose(&c, "m1").await.unwrap();
    let begun = std::time::Instant::now();
    let got = t.suggest(&["a.txt", "new.txt"]).await.unwrap();
    // Git is stopped once it has said more than is sent, and not waited for.
    assert!(begun.elapsed() < Duration::from_secs(15), "{:?}", begun.elapsed());
    assert!(!got.whole);
    let b = &server.bodies()[0];
    let text = b["messages"].as_array().unwrap().last().unwrap()["content"].to_string();
    assert!(text.len() > most / 2 && text.len() < most + 4096, "{} of {most}", text.len());
    assert!(text.contains("cut short"));
    // The answer is kept to its limit too.
    let long = Server::saying(&"word ".repeat(10_000)).await;
    let c = t.account("openai-compatible", Some(&long.url), None).await;
    t.choose(&c, "m1").await.unwrap();
    let most = t.limit("The answer that is kept").await as usize;
    let got = t.suggest(&["a.txt"]).await.unwrap();
    assert!(got.message.len() <= most && got.message.len() > most - 10, "{}", got.message.len());
}

/// What Axiom or the folder's rules keep from agents, and what is protected, goes to no model.
#[tokio::test]
async fn what_is_protected_or_kept_is_not_sent() {
    let mut t = T::new().await;
    t.repository();
    let w = t.w();
    std::fs::create_dir(w.join(".axiom")).unwrap();
    let rules = "version = 1\n[[rule]]\nid='env'\ntool='read'\npaths=['**/.env*']\ndecision='ask'\n\
         [[rule]]\nid='sub'\ntool='read'\npaths=['sub/secret.txt']\ndecision='deny'\n";
    std::fs::write(w.join(".axiom/policy.toml"), rules).unwrap();
    std::fs::write(w.join("a.txt"), "Add one\nplain\n").unwrap();
    std::fs::write(w.join(".envrc"), "export TOKEN=SECRET-ONE\n").unwrap();
    std::fs::write(w.join(".env.local"), "TOKEN=SECRET-TWO\n").unwrap();
    std::fs::create_dir(w.join(".aws")).unwrap();
    std::fs::write(w.join(".aws/credentials"), "SECRET-THREE\n").unwrap();
    let server = Server::saying("Plain").await;
    let c = t.account("openai-compatible", Some(&server.url), None).await;
    t.choose(&c, "m1").await.unwrap();
    let chosen = ["a.txt", ".envrc", ".env.local", ".aws/credentials"];
    let got = t.suggest(&chosen).await.unwrap();
    let sent = server.bodies()[0].to_string();
    assert!(sent.contains("+plain"), "{sent}");
    for secret in ["SECRET-ONE", "SECRET-TWO", "SECRET-THREE", ".envrc", ".env.local", ".aws"] {
        assert!(!sent.contains(secret), "{secret}: {sent}");
    }
    let left: Vec<(&str, &str)> =
        got.left.iter().map(|l| (l.path.as_str(), l.why.as_str())).collect();
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(left[0].0 == ".envrc" && left[0].1.contains("protected"), "{left:?}");
    assert!(left[1].0 == ".env.local" && left[1].1.contains("rules"), "{left:?}");
    assert!(left[2].0 == ".aws/credentials" && left[2].1.contains("protected"), "{left:?}");
    assert!(!t.audit().await[0].contains(".envrc"));
    // A person sees that they have changed, and which of them no model is given.
    let kept = t.kept(None).await;
    let no: Vec<&str> = kept.iter().filter(|k| k.1).map(|k| k.0.as_str()).collect();
    assert_eq!(no, [".aws/credentials", ".axiom/policy.toml", ".env.local", ".envrc"]);
    assert!(kept.contains(&("a.txt".into(), false)), "{kept:?}");
    // Only what may not be sent: nobody is asked.
    let e = t.suggest(&[".envrc", ".env.local"]).await.unwrap_err();
    assert!(e.message.contains("may be sent"), "{e:?}");
    assert_eq!(server.heard().len(), 1);
    let before = server.heard().len();
    // A repository inside the folder is held to the folder's rules too, not only to its own.
    let sub = w.join("sub");
    std::fs::create_dir(&sub).unwrap();
    git(&sub, &["init", "-q", "-b", "main"]);
    std::fs::write(sub.join("open.txt"), "open\n").unwrap();
    std::fs::write(sub.join("secret.txt"), "SECRET-FOUR\n").unwrap();
    let seen = |p: &str| {
        let digest = Some(axiom_tools::fs::digest(&std::fs::read(sub.join(p)).unwrap()));
        CopySeen { path: p.into(), digest, run: false, there: None }
    };
    let files = vec![seen("open.txt"), seen("secret.txt")];
    let call = Call::GitMessage { session: t.s.clone(), repository: Some("sub".into()), files };
    let got: Suggested = serde_json::from_value(t.c.call(call).await.unwrap()).unwrap();
    assert_eq!(server.heard().len(), before + 1);
    let sent = server.bodies().last().unwrap().to_string();
    assert!(sent.contains("+open") && !sent.contains("SECRET-FOUR"), "{sent}");
    let left: Vec<&str> = got.left.iter().map(|l| l.path.as_str()).collect();
    assert_eq!(left, ["secret.txt"]);
    let kept = t.kept(Some("sub")).await;
    assert_eq!(kept, [("open.txt".into(), false), ("secret.txt".into(), true)]);
}

/// A file chosen where a folder was brings in nothing of what the folder held.
#[tokio::test]
async fn only_the_chosen_files_are_in_the_diff() {
    let mut t = T::new().await;
    t.repository();
    let w = t.w();
    std::fs::create_dir(w.join("x")).unwrap();
    std::fs::write(w.join("x/inside.txt"), "SECRET-SIX\n").unwrap();
    git(&w, &["add", "-A"]);
    git(&w, &["commit", "-q", "-m", "Add x"]);
    std::fs::write(w.join("café.txt"), "before\n").unwrap();
    git(&w, &["add", "-A"]);
    git(&w, &["commit", "-q", "-m", "Add café"]);
    std::fs::remove_dir_all(w.join("x")).unwrap();
    std::fs::write(w.join("x"), "a file now\n").unwrap();
    // A name git would write in quotes by default is sent all the same.
    std::fs::write(w.join("café.txt"), "after\n").unwrap();
    let server = Server::saying("Plain").await;
    let c = t.account("openai-compatible", Some(&server.url), None).await;
    t.choose(&c, "m1").await.unwrap();
    let got = t.suggest(&["x", "café.txt"]).await.unwrap();
    let sent = server.bodies()[0].to_string();
    assert!(sent.contains("+a file now") && sent.contains("+after"), "{sent}");
    assert!(!sent.contains("SECRET-SIX") && !sent.contains("inside.txt"), "{sent}");
    assert!(!got.whole, "what was left of the diff is said");
}

/// A server can say anything back, also the key it was sent: nothing that is said or kept has it.
#[tokio::test]
async fn the_key_is_in_nothing_that_is_said_or_kept() {
    let mut t = T::new().await;
    t.repository();
    std::fs::write(t.w().join("a.txt"), "Add one\nkeyed\n").unwrap();
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (f2, cut) = (fail.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let cut2 = cut.clone();
    let echo = Arc::new(move |all: &str| {
        let auth = all.lines().find(|l| l.to_lowercase().starts_with("authorization")).unwrap();
        // The key across where the answer is cut.
        if cut2.load(std::sync::atomic::Ordering::SeqCst) {
            let pad = "w ".repeat((8 * 1024 - KEY.len() / 2) / 2);
            return (200, stream(&format!("{pad}{KEY}"), false));
        }
        if f2.load(std::sync::atomic::Ordering::SeqCst) {
            let e = json!({"error": {"message": format!("refused {auth} and {all}"), "type": "x"}});
            return (401, e.to_string());
        }
        (200, stream(&format!("Fix it with {auth}"), false))
    });
    let server = Server::start(echo).await;
    let c = t.account("openai-compatible", Some(&server.url), Some(KEY)).await;
    let chosen = t.choose(&c, "m1").await.unwrap().to_string();
    let got = t.suggest(&["a.txt"]).await.unwrap();
    assert!(server.heard()[0].contains(KEY), "the key went where it belongs");
    assert!(got.message.starts_with("Fix it with") && !got.message.contains(KEY), "{got:?}");
    cut.store(true, std::sync::atomic::Ordering::SeqCst);
    let got = t.suggest(&["a.txt"]).await.unwrap();
    assert!(!got.message.contains(&KEY[..KEY.len() / 2]), "{}", &got.message[8000..]);
    cut.store(false, std::sync::atomic::Ordering::SeqCst);
    fail.store(true, std::sync::atomic::Ordering::SeqCst);
    let e = t.suggest(&["a.txt"]).await.unwrap_err();
    assert!(e.message.contains("refused") && !format!("{e:?}").contains(KEY), "{e:?}");
    assert!(!chosen.contains(KEY));
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    for _ in 0..1000 {
        if !t.f.paths.token().exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    for e in walkdir(&t.f.paths.data) {
        let b = std::fs::read(&e).unwrap_or_default();
        assert!(!b.windows(KEY.len()).any(|w| w == KEY.as_bytes()), "{e:?}");
    }
}

fn walkdir(d: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(walkdir(&p)) } else { out.push(p) }
    }
    out
}

/// A connection that is removed leaves nothing that points at it: the client for short texts is off.
#[tokio::test]
async fn removing_its_connection_turns_it_off() {
    let mut t = T::new().await;
    t.repository();
    std::fs::write(t.w().join("a.txt"), "Add one\nx\n").unwrap();
    let server = Server::saying("X").await;
    let c = t.account("openai-compatible", Some(&server.url), None).await;
    let other = t.account("lm-studio", Some(&server.url), None).await;
    t.choose(&c, "m1").await.unwrap();
    // Another going changes nothing.
    t.c.call(Call::ConnectionRemove { connection: other }).await.unwrap();
    assert_eq!(t.chosen().await["connection"], c.as_str());
    t.c.call(Call::ConnectionRemove { connection: c.clone() }).await.unwrap();
    assert_eq!(t.chosen().await, Value::Null);
    assert!(t.suggest(&["a.txt"]).await.unwrap_err().message.contains("no model"));
    assert!(!t.f.paths.data.join("texts.json").exists());
    t.restart().await;
    assert_eq!(t.chosen().await, Value::Null);
    // One whose connection went another way, while the host was away, points at nothing either.
    let again = t.account("openai-compatible", Some(&server.url), None).await;
    t.choose(&again, "m1").await.unwrap();
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    for _ in 0..1000 {
        if !t.f.paths.token().exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    std::fs::write(t.f.paths.data.join("connections.json"), "[]").unwrap();
    t.c = T::host(&t.f, &t.vault).await;
    assert_eq!(t.chosen().await, Value::Null);
    let e = refused(t.c.call(t.message(&["a.txt"])).await);
    assert!(e.message.contains("no model"), "{e:?}");
    assert!(server.heard().is_empty());
}
