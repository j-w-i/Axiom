//! The command itself, against a host in this process.

// A test's helpers fail the test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    io::{Read, Write},
    process::{Command, Output, Stdio},
    time::Duration,
};

use axiom_host::{Config, Host, client::Client, paths::Paths};
use axiom_proto::{Call, SessionId};

struct Fixture {
    dir: tempfile::TempDir,
    paths: Paths,
}
fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().join("d"));
    tokio::spawn(Host::start(Config::new(paths.clone())).unwrap().serve());
    Fixture { dir, paths }
}
impl Fixture {
    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_axiom"));
        c.args(args).env("AXIOM_DATA", &self.paths.data);
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
    async fn client(&self) -> Client {
        let c = Client::connect(&self.paths, "test");
        tokio::time::timeout(Duration::from_secs(10), c)
            .await
            .expect("a host that answers")
            .unwrap()
    }
    async fn session(&self, title: &str) -> SessionId {
        let call = Call::SessionCreate { title: title.into(), workspace: None };
        let v = self.client().await.call(call).await.unwrap();
        SessionId(v["session"].as_str().unwrap().into())
    }
    fn script(&self, steps: &str) -> String {
        let p = self.dir.path().join("script");
        std::fs::write(&p, steps).unwrap();
        p.to_str().unwrap().to_owned()
    }
}
fn clean(bytes: &[u8]) -> String {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let bad = |c: char| c.is_control() && c != '\n' || matches!(c, '\u{202a}'..='\u{202e}');
    assert!(!text.contains(bad), "{text:?}");
    text
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_it_prints_moves_the_terminal() {
    let f = fixture();
    let s = f.session("a\u{9b}31m\u{202e}\u{7f}").await;
    let out = f.run(&["sessions"]);
    assert!(clean(&out.stdout).contains(r"a\u009b31m\u202e\u007f"));
    let evil = f.script("{\"do\":\"\\u001b]0;pwned\\u0007\\u001b[31mred\"}\n");
    for args in [
        vec!["replay", &s.0, &evil],
        vec!["follow", "\u{1b}[31m\u{202e}"],
        vec!["new", "t", "/\u{1b}[31m\nno such"],
        vec!["replay", &s.0, &evil, "\u{1b}"],
    ] {
        let out = f.run(&args);
        assert!(!out.status.success());
        let text = clean(&out.stderr);
        assert_eq!(text.lines().count(), 1, "{text:?}");
    }
    let usage = f.run(&["\u{1b}"]);
    assert!(clean(&usage.stderr).lines().count() > 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_stops_quietly_when_its_reader_has() {
    let f = fixture();
    for _ in 0..40 {
        f.client()
            .await
            .call(Call::SessionCreate { title: "t".into(), workspace: Some("w".repeat(4000)) })
            .await
            .unwrap();
    }
    // More than a pipe holds.
    let mut c = f.command(&["sessions"]).spawn().unwrap();
    drop(c.stdout.take());
    let mut said = String::new();
    c.stderr.take().unwrap().read_to_string(&mut said).unwrap();
    assert!(c.wait().unwrap().success());
    assert_eq!(said, "");
}

#[tokio::test(flavor = "multi_thread")]
async fn all_sessions_are_listed() {
    let f = fixture();
    for _ in 0..205 {
        f.session("t").await;
    }
    let all: serde_json::Value = serde_json::from_slice(&f.run(&["sessions"]).stdout).unwrap();
    assert_eq!(all.as_array().unwrap().len(), 205);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_signal_ends_it_even_while_nobody_reads() {
    let f = fixture();
    let s = f.session("t").await;
    let text = "x".repeat(900_000);
    let script = f.script(&format!(
        "{{\"do\":\"start\",\"item\":\"p\",\"kind\":\"prose\"}}\n{{\"do\":\"text\",\"item\":\"p\",\"text\":\"{text}\"}}\n{{\"do\":\"end\",\"item\":\"p\",\"outcome\":\"completed\"}}\n"
    ));
    assert!(f.run(&["replay", &s.0, &script, "0"]).status.success());
    for (signal, code) in [("INT", 130), ("TERM", 143), ("HUP", 129)] {
        let mut c = f.command(&["follow", &s.0]).spawn().unwrap();
        // Blocked: the pipe is full, and it is not read.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let id = c.id().to_string();
        assert!(Command::new("kill").args(["-s", signal, &id]).status().unwrap().success());
        assert_eq!(c.wait().unwrap().code(), Some(code));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_for_bedrock_is_read_and_has_a_region() {
    let f = fixture();
    let connect = |args: &[&str]| {
        let mut c = f.command(&[&["connect", "Work", "bedrock"], args].concat());
        let mut c = c.stdin(Stdio::piped()).spawn().unwrap();
        c.stdin.take().unwrap().write_all(b"sk-canary-5\n").unwrap();
        c.wait_with_output().unwrap()
    };
    let here = "https://bedrock-runtime.eu-west-2.amazonaws.com";
    for bad in [&["--key"][..], &["https://evil.example", "--key"], &[here]] {
        let o = connect(bad);
        let said = clean(&o.stderr);
        assert!(!o.status.success() && said.contains("Amazon Bedrock"), "{said}");
        assert!(!said.contains("canary"));
    }
    let o = connect(&[here, "--key"]);
    assert!(o.status.success(), "{}", clean(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let all = clean(&f.run(&["connections"]).stdout);
    assert!(all.contains(here) && !all.contains("canary"), "{all}");
    // Its models are named by hand.
    let o = f.run(&["models", v["connection"].as_str().unwrap()]);
    assert_eq!((o.status.success(), clean(&o.stdout).trim()), (true, "[]"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_shown_in_the_windows_and_nothing_begins() {
    let f = fixture();
    let folder = f.dir.path().to_str().unwrap().to_owned();
    f.client().await;
    let o = f.run(&["open", &folder]);
    assert_eq!(o.status.code(), Some(1), "a terminal is no window");
    assert!(clean(&o.stderr).contains("no window"));
    let window = Client::connect(&f.paths, "axiom-app/test");
    let mut window = tokio::time::timeout(Duration::from_secs(10), window).await.unwrap().unwrap();
    assert_eq!(f.run(&["open", &folder]).status.code(), Some(0));
    let real = std::fs::canonicalize(&folder).unwrap();
    loop {
        let m = tokio::time::timeout(Duration::from_secs(10), window.next()).await.unwrap();
        if let axiom_proto::Message::Open { open, filled } = m.unwrap() {
            assert_eq!((std::path::Path::new(&open), filled), (&*real, None));
            break;
        }
    }
    for bad in ["no/such/folder", "script"] {
        f.script("x");
        assert_eq!(
            f.run(&["open", f.dir.path().join(bad).to_str().unwrap()]).status.code(),
            Some(1)
        );
    }
    let call = Call::Open { path: "relative".into(), prompt: None };
    assert!(f.client().await.call(call).await.is_err());
    let all = f.client().await.call(Call::list()).await.unwrap();
    assert!(all.as_array().unwrap().is_empty(), "nothing has begun");
}

#[tokio::test(flavor = "multi_thread")]
async fn words_are_handed_to_a_window_as_they_are_seen_and_nothing_is_sent() {
    let f = fixture();
    let folder = f.dir.path().to_str().unwrap().to_owned();
    let window = Client::connect(&f.paths, "axiom-app/test");
    let mut window = tokio::time::timeout(Duration::from_secs(10), window).await.unwrap().unwrap();
    let piped = |words: &[u8]| {
        let mut c = f.command(&["open", &folder, "--prompt", "-"]);
        let mut c = c.stdin(Stdio::piped()).spawn().unwrap();
        // It may have ended before it has read all of it.
        let _ = c.stdin.take().unwrap().write_all(words);
        c.wait_with_output().unwrap()
    };
    // Refused: nothing is shown.
    for (o, why) in [
        (f.run(&["open", &folder, "--prompt", " \n"]), "no words"),
        (piped("é".repeat(axiom_proto::PROMPT + 1).as_bytes()), "8000"),
        (piped(&vec![b'x'; 900_000]), "8000"),
        (f.run(&["open", &folder, "--prompt"]), "usage"),
        (f.run(&["open", &folder, "--prompt", "a", "b"]), "usage"),
    ] {
        assert_eq!(o.status.code(), Some(1));
        assert!(clean(&o.stderr).contains(why), "{}", clean(&o.stderr));
    }
    let o = f.run(&["--json", "open", &folder, "--prompt", "Fix\u{202e} it\u{200b}"]);
    let said: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!((&said["windows"], &said["hidden"]), (&1.into(), &2.into()));
    let mut shown = async || loop {
        let m = tokio::time::timeout(Duration::from_secs(10), window.next()).await.unwrap();
        if let axiom_proto::Message::Open { filled, .. } = m.unwrap() {
            break filled.map(|f| (f.prompt, f.hidden));
        }
    };
    assert_eq!(shown().await, Some(("Fix it".into(), 2)));
    assert_eq!(piped(b"One.\n\nTwo.\n").status.code(), Some(0));
    assert_eq!(shown().await, Some(("One.\n\nTwo.".into(), 0)));
    let all = f.client().await.call(Call::list()).await.unwrap();
    assert!(all.as_array().unwrap().is_empty(), "nothing has begun");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_cut_short_and_staying_awake_are_asked_for() {
    let f = fixture();
    let s = f.session("t").await;
    // There is no such agent: it was understood.
    for args in [vec!["continue", &s.0, "a", "r"], vec!["continue", &s.0, "a", "r", "--anew"]] {
        let out = f.run(&args);
        assert!(!out.status.success());
        assert!(clean(&out.stderr).contains("no such agent"), "{out:?}");
    }
    assert!(clean(&f.run(&["awake", "plugged"]).stdout).contains("plugged"));
    assert!(clean(&f.run(&["awake"]).stdout).contains("plugged"));
    assert!(clean(&f.run(&["awake", "never"]).stdout).contains("never"));
    assert!(!f.run(&["awake", "always"]).status.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn how_the_host_is_and_what_was_used() {
    let f = fixture();
    let s = f.session("Not-to-be-told").await;
    let out = f.run(&["doctor"]);
    let text = clean(&out.stdout);
    // Which programs this computer has is its own.
    assert!(matches!(out.status.code(), Some(0 | 2)), "{out:?}");
    assert!(text.contains("1 session, schema") && !text.contains("Not-to-be-told"), "{text}");
    let v: serde_json::Value =
        serde_json::from_slice(&f.run(&["--json", "doctor"]).stdout).unwrap();
    assert_eq!(v["journal"]["sessions"], 1);
    assert!(clean(&f.run(&["usage"]).stdout).contains("Nothing was used"));
    let script = f.script(
        "{\"do\":\"agent\",\"name\":\"L\",\"model\":\"m\"}\n{\"do\":\"finish\",\"outcome\":\"completed\"}",
    );
    assert!(f.run(&["replay", &s.0, &script, "0"]).status.success());
    let by = |by: &str| clean(&f.run(&["usage", "--by", by, "--since", "2026-01-01"]).stdout);
    for _ in 0..100 {
        if by("session").contains("Not-to-be-told") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(by("session").contains("Nobody said how much 1 of 1 runs used."), "{}", by("session"));
    assert!(!f.run(&["usage", "--by", "colour"]).status.success());
    // Where there is none.
    let none = tempfile::tempdir().unwrap();
    let mut c = f.command(&["doctor"]);
    std::fs::create_dir(none.path().join("d")).unwrap();
    std::fs::write(none.path().join("d/host.log"), "first\nthe disk is \u{1b}[2Jfull\n").unwrap();
    let out = c.env("AXIOM_DATA", none.path().join("d")).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let text = clean(&out.stdout);
    assert!(
        text.contains("its journal: not there") && text.contains("first\n  the disk is"),
        "{text}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_limits_are_told_in_words_and_as_json() {
    let f = fixture();
    let told = f.client().await.call(Call::Limits {}).await.unwrap();
    let o = f.run(&["--json", "limits"]);
    assert_eq!(o.status.code(), Some(0));
    let text = clean(&o.stdout);
    assert_eq!(text.lines().count(), 1);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), told);
    let o = f.run(&["limits"]);
    assert_eq!(o.status.code(), Some(0));
    let text = clean(&o.stdout);
    for l in told.as_array().unwrap() {
        let what = l["what"].as_str().unwrap();
        assert_eq!(text.matches(&format!("\n  {what} ")).count(), 1, "{what} in {text}");
        assert!(format!("\n{text}").contains(&format!("\n{}\n", l["of"].as_str().unwrap())));
    }
    let line = |what: &str| text.lines().find(|l| l.contains(what)).unwrap().to_owned();
    assert!(line("An agent's copy of a folder").ends_with(" GiB"));
    assert_eq!(f.run(&["limits", "more"]).status.code(), Some(1));
    // Of accounts' plans, nothing has been said to this host.
    let o = f.run(&["--json", "plans"]);
    assert_eq!((o.status.code(), clean(&o.stdout).as_str()), (Some(0), "[]\n"));
    let o = f.run(&["plans"]);
    assert!(clean(&o.stdout).starts_with("No program has said"), "{o:?}");
}

/// What needs a program that plays a script (`harness/tests/fake`): as the host's own tests of
/// harnesses, not built where its `/bin/sh` and its name without `.exe` are not.
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod scripted {
    use axiom_proto::{Access, AgentId, Answer, Body, Execution, Message, Outcome};
    use serde_json::{Value, json};

    use super::*;

    const FAKE: &str = env!("CARGO_BIN_EXE_cli-fake-agent");

    struct Asked {
        f: Fixture,
        session: SessionId,
        agent: String,
    }

    /// An agent whose program plays a script (`harness/tests/fake`), as Goose: no real harness is run.
    /// `started`: its program was allowed to start, and has been told `hello`.
    async fn asked(script: &[Value], started: bool) -> Asked {
        let dir = tempfile::tempdir().unwrap();
        for d in ["w", "home", "bin"] {
            std::fs::create_dir(dir.path().join(d)).unwrap();
        }
        std::fs::copy(FAKE, dir.path().join("bin/goose")).unwrap();
        let text: String = script.iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(dir.path().join("bin/script.jsonl"), text).unwrap();
        let paths = Paths::new(dir.path().join("d"));
        let mut config = Config::new(paths.clone());
        config.home = Some(dir.path().join("home"));
        config.programs = Some(vec![dir.path().join("bin")]);
        tokio::spawn(Host::start(config).unwrap().serve());
        let f = Fixture { dir, paths };
        let w = std::fs::canonicalize(f.dir.path().join("w")).unwrap();
        let c = &mut f.client().await;
        let call = Call::SessionCreate {
            title: "t".into(),
            workspace: Some(w.to_str().unwrap().to_owned()),
        };
        let session = SessionId(c.call(call).await.unwrap()["session"].as_str().unwrap().into());
        let call = Call::AgentAdd {
            session: session.clone(),
            name: "Lead".into(),
            execution: Execution { harness: "goose".into(), ..Execution::default() },
            access: Access::Ask,
            trust: true,
            apart: false,
        };
        let agent = c.call(call).await.unwrap()["agent"].as_str().unwrap().to_owned();
        if started {
            c.call(Call::Follow { session: session.clone(), after: 0 }).await.unwrap();
            let (s, a) = (session.clone(), AgentId(agent.clone()));
            c.call(Call::Prompt {
                session: s,
                agent: a,
                text: "hello".into(),
                key: None,
                when: None,
                with: Vec::new(),
            })
            .await
            .unwrap();
            loop {
                let m =
                    tokio::time::timeout(Duration::from_secs(30), c.next()).await.unwrap().unwrap();
                let Message::Events { events, .. } = m else { continue };
                for e in events {
                    match e.body {
                        Body::RequestOpened { request, digest, .. } => {
                            let (session, answer) = (session.clone(), Answer::Once);
                            let call =
                                Call::Answer { session, request, answer, digest, words: None };
                            c.call(call).await.unwrap();
                        }
                        Body::RunEnded { outcome, .. } => {
                            assert_eq!(outcome, Outcome::Completed);
                            return Asked { f, session, agent };
                        }
                        _ => {}
                    }
                }
            }
        }
        Asked { f, session, agent }
    }
    impl Asked {
        fn say(&self, json: bool, text: &str) -> (Option<i32>, String, String) {
            let mut args = vec!["say", "--wait", &self.session.0, &self.agent, text];
            if json {
                args.insert(0, "--json");
            }
            let o = self.f.run(&args);
            (o.status.code(), clean(&o.stdout), clean(&o.stderr))
        }
        fn heard(&self) -> String {
            std::fs::read_to_string(self.f.dir.path().join("bin/heard.jsonl")).unwrap_or_default()
        }
    }

    // Goose, by the Agent Client Protocol, as `harness/tests/fake` plays it.
    fn acp(more: &[Value]) -> Vec<Value> {
        let mut all = vec![
            json!({"hear": {"method": "initialize"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {}}}}),
            json!({"hear": {"method": "session/new"}}),
            json!({"say": {"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1"}}}),
            hear("hello"),
            end(2),
        ];
        all.extend_from_slice(more);
        all
    }
    fn hear(text: &str) -> Value {
        json!({"hear": {"method": "session/prompt", "params": {"prompt": [{"type": "text", "text": text}]}}})
    }
    fn words(id: &str, t: &str) -> Value {
        let u = json!({"sessionUpdate": "agent_message_chunk", "messageId": id, "content": {"type": "text", "text": t}});
        json!({"say": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": u}}})
    }
    fn end(id: u64) -> Value {
        json!({"say": {"jsonrpc": "2.0", "id": id, "result": {"stopReason": "end_turn"}}})
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_script_waits_for_the_answer() {
        let t = asked(
            &acp(&[
                hear("first"),
                words("m1", "One"),
                words("m1", " answer."),
                end(3),
                hear("--json"),
                words("m2", "Another."),
                end(4),
                hear("nobody answers this"),
                json!({"say": {"jsonrpc": "2.0", "id": 5, "error": {"code": -32603, "message": "nobody is there"}}}),
            ]),
            true,
        )
        .await;
        assert_eq!(t.say(false, "first"), (Some(0), "One answer.\n".into(), String::new()));
        // The answer to this, not the one before.
        let (code, out, _) = t.say(true, "--json");
        let v: Value = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(
            (code, &v["text"], &v["outcome"]),
            (Some(0), &"Another.".into(), &"completed".into())
        );
        assert_eq!(out.lines().count(), 1);
        assert!(t.heard().contains(r#""text":"--json""#), "words are words");
        let (code, _, err) = t.say(false, "nobody answers this");
        assert_eq!(code, Some(2), "{err}");
        assert!(err.contains("nobody is there"), "{err}");
    }

    /// Also whether its program may start at all.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_wait_ends_when_a_person_is_asked_and_answers_nothing() {
        let t = asked(&acp(&[]), false).await;
        let (code, _, err) = t.say(false, "make it");
        assert_eq!(code, Some(3), "{err}");
        assert!(err.contains("a person is asked") && err.contains("goose acp"), "{err}");
        // Said while it is asked: the same.
        let (code, out, _) = t.say(true, "and this");
        let v: Value = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(code, Some(3));
        assert!(v["request"].as_str().is_some_and(|r| !r.is_empty()), "{v}");
        let waits = t.f.run(&["--json", "waiting"]);
        let v: Value = serde_json::from_slice(&waits.stdout).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 1, "it is asked still");
        assert_eq!(clean(&waits.stdout).lines().count(), 1);
        assert!(!t.f.dir.path().join("bin/seen.json").exists(), "nothing was started");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn events_are_lines_of_json() {
        let t = asked(&acp(&[hear("go"), words("m1", "Said\nin two lines."), end(3)]), true).await;
        assert_eq!(t.say(false, "go").0, Some(0));
        let mut p = t.f.command(&["--json", "follow", &t.session.0]).spawn().unwrap();
        let out = std::io::BufReader::new(p.stdout.take().unwrap());
        let mut found = false;
        for l in std::io::BufRead::lines(out) {
            let v: Value = serde_json::from_str(&l.unwrap()).unwrap();
            found = found || v["body"]["text"] == "Said\nin two lines.";
            if v["body"]["type"] == "run.ended" && found {
                break;
            }
        }
        p.kill().unwrap();
        p.wait().unwrap();
        assert!(found);
    }

    /// An account's model runs in DeepSeek Harness, which reads a folder's own settings whatever it is
    /// told: it starts only where a person has said they may take effect.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_accounts_model_starts_where_the_folders_settings_are_allowed() {
        let dir = tempfile::tempdir().unwrap();
        for d in ["w", "home", "bin"] {
            std::fs::create_dir(dir.path().join(d)).unwrap();
        }
        std::fs::copy(FAKE, dir.path().join("bin/dsh")).unwrap();
        std::fs::write(dir.path().join("bin/script.jsonl"), "").unwrap();
        let paths = Paths::new(dir.path().join("d"));
        let mut config = Config::new(paths.clone());
        config.home = Some(dir.path().join("home"));
        config.programs = Some(vec![dir.path().join("bin")]);
        tokio::spawn(Host::start(config).unwrap().serve());
        let f = Fixture { dir, paths };
        let w = std::fs::canonicalize(f.dir.path().join("w")).unwrap();
        let call = Call::SessionCreate {
            title: "t".into(),
            workspace: Some(w.to_str().unwrap().to_owned()),
        };
        let s = f.client().await.call(call).await.unwrap()["session"].as_str().unwrap().to_owned();
        let o = f.run(&["--json", "connect", "here", "lm-studio", "http://127.0.0.1:1/v1"]);
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        let c = v["connection"].as_str().unwrap();
        let add = |name: &str, more: &[&str]| {
            let mut args = vec!["--json", "agent", &s, name, c, "m-1", "ask"];
            args.extend_from_slice(more);
            f.run(&args)
        };
        let o = add("Not", &[]);
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(
            !o.status.success() && err.contains("cannot be told to ignore the folder"),
            "{err}"
        );
        assert!(!add("X", &["--other"]).status.success());
        let o = add("Yes", &["--trust"]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        // A person is asked whether it may start.
        let o = f.run(&["say", "--wait", &s, v["agent"].as_str().unwrap(), "go"]);
        assert_eq!(o.status.code(), Some(3), "{}", String::from_utf8_lossy(&o.stderr));
    }

    /// What starts at a time (decision 0027), from a terminal.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_schedule_is_made_run_and_removed() {
        let t = asked(&acp(&[]), false).await;
        let at = t.f.dir.path().join("w").to_str().unwrap().to_owned();
        let list = || -> Vec<Value> {
            serde_json::from_slice(&t.f.run(&["--json", "schedule"]).stdout).unwrap()
        };
        let add = ["schedule", "add", "Review", &at, "weekdays 09:00", "ask", "hello"];
        // Refused as an agent is: its folder's own settings are not allowed to take effect.
        let out = t.f.run(&[&add[..], &["--harness", "goose"]].concat());
        assert!(clean(&out.stderr).contains("may take effect"));
        for wrong in [
            &["schedule", "add", "Review", &at, "nine", "ask", "hello", "--harness", "goose"][..],
            &["schedule", "add", "Review", "/no/such", "09:00", "ask", "hello"],
            &["schedule", "add", "Review", &at, "09:00", "ask", "hello", "--model"],
            &["schedule", "add", "Review", &at, "09:00", "all", "hello"],
            &["schedule", "run", "k_none"],
            &["schedule", "off"],
        ] {
            assert!(!t.f.run(wrong).status.success(), "{wrong:?}");
        }
        assert!(list().is_empty());
        let out = t.f.run(&[&add[..], &["--harness", "goose", "--trust"]].concat());
        assert!(out.status.success(), "{}", clean(&out.stderr));
        let one = list().remove(0);
        assert_eq!(one["when"], json!({"kind": "daily", "minute": 540, "days": [1, 2, 3, 4, 5]}));
        assert!(one["on"] == true && one["next"].is_u64());
        let id = one["id"].as_str().unwrap();
        assert!(t.f.run(&["schedule", "off", id]).status.success());
        assert!(list()[0]["on"] == false && list()[0].get("next").is_none());
        // Now, by hand: it waits for its person, as `axiom waiting` says.
        let run: Value = serde_json::from_slice(&t.f.run(&["schedule", "run", id]).stdout).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !clean(&t.f.run(&["waiting"]).stdout).contains(run["session"].as_str().unwrap()) {
            assert!(std::time::Instant::now() < until);
        }
        assert!(t.f.run(&["schedule", "remove", id]).status.success());
        assert!(list().is_empty());
    }
}

/// Listed, chosen by name, and here once. The home is this test's own.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn earlier_conversations_are_listed_and_brought_in() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let at = std::fs::canonicalize(dir.path()).unwrap();
    let folder = at.join("w").to_str().unwrap().to_owned();
    let name: String =
        folder.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let kept = at.join("home/.claude/projects").join(name);
    for d in [&at.join("w"), &at.join("bin"), &kept] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::copy(env!("CARGO_BIN_EXE_cli-fake-agent"), at.join("bin/claude")).unwrap();
    let said = serde_json::json!({"type": "user", "cwd": folder, "message": {"content": "Mend it"},
        "timestamp": "2026-11-02T10:00:00Z"});
    std::fs::write(kept.join("c1.jsonl"), said.to_string()).unwrap();
    let paths = Paths::new(at.join("d"));
    let mut c = Config::new(paths.clone());
    c.home = Some(at.join("home"));
    c.programs = Some(vec![at.join("bin")]);
    tokio::spawn(Host::start(c).unwrap().serve());
    let f = Fixture { dir, paths };
    f.client().await;
    let o = f.run(&["bring", &folder]);
    let out = clean(&o.stdout);
    assert!(out.starts_with("Claude Code: these can hold secrets you pasted\n  c1  2026-11-02"));
    assert!(out.contains("Mend it") && out.contains("Codex: no conversations"), "{out}");
    let bring = ["bring", &folder, "claude", "work", "c1"];
    let o = f.run(&bring);
    assert_eq!(o.status.code(), Some(0), "{}", clean(&o.stderr));
    assert!(clean(&o.stdout).starts_with("c1  is here: s_b"));
    assert!(clean(&f.run(&bring).stdout).starts_with("c1  was here already: s_b"));
    let o = f.run(&["--json", "bring", &folder, "claude"]);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["claude"]["conversations"][0]["session"].as_str().unwrap().starts_with("s_b"));
    let o = f.run(&["bring", &folder, "claude", "work", "c2"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(clean(&o.stdout).contains("not there"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_is_named() {
    let f = fixture();
    let s = f.session("first words").await;
    let title = || {
        let o = f.run(&["--json", "sessions"]);
        let all: serde_json::Value = serde_json::from_str(&clean(&o.stdout)).unwrap();
        all[0]["title"].as_str().unwrap().to_owned()
    };
    assert!(f.run(&["title", &s.0, "The parser"]).status.success());
    assert_eq!(title(), "The parser");
    let o = f.run(&["title", &s.0, " "]);
    assert!(!o.status.success() && clean(&o.stderr).contains("has words"));
    assert_eq!(title(), "The parser");
    assert!(f.run(&["title", &s.0]).status.success());
    assert_eq!(title(), "first words");
    assert!(!f.run(&["title", "s_none", "x"]).status.success());
}
