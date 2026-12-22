//! Earlier conversations of Claude Code and Codex, through the real socket (decision 0026). Their
//! files are written here by hand; no folder of a real person is read, and no real harness runs.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

use axiom_host::{Config, client::Client};
use axiom_proto::*;
use serde_json::{Value, json};

use crate::common;
use common::*;

const FAKE: &str = env!("CARGO_BIN_EXE_host-fake-agent");
const ONE: &str = "0b1f3c1e-1111-4222-8333-944455556666";
const TWO: &str = "7c2e0000-1111-4222-8333-944455556666";

struct T {
    f: Fixture,
    c: Client,
}

impl T {
    async fn new() -> Self {
        let f = fixture();
        for d in ["w/a-b", "w/a/b", "home/.claude/projects", "home/.codex/sessions", "bin", "out"] {
            std::fs::create_dir_all(f.dir.path().join(d)).unwrap();
        }
        for name in ["claude", "codex"] {
            std::fs::copy(FAKE, f.dir.path().join("bin").join(name)).unwrap();
        }
        let mut c = Config::new(f.paths.clone());
        c.home = Some(f.dir.path().join("home"));
        c.programs = Some(vec![f.dir.path().join("bin")]);
        f.serve_with(c);
        let c = f.client().await;
        Self { f, c }
    }
    fn at(&self, s: &str) -> PathBuf {
        std::fs::canonicalize(self.f.dir.path()).unwrap().join(s)
    }
    fn folder(&self) -> String {
        self.at("w/a-b").to_str().unwrap().into()
    }
    /// Where Claude Code keeps the folder's.
    fn kept(&self) -> PathBuf {
        let name = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
        let d: String = self.folder().chars().map(name).collect();
        let d = self.at("home/.claude/projects").join(d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn write(&self, id: &str, lines: &[Value]) -> PathBuf {
        let p = self.kept().join(format!("{id}.jsonl"));
        std::fs::write(&p, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        p
    }
    async fn look(&mut self, program: &str) -> Looked {
        let call =
            Call::ImportLook { folder: self.folder(), program: program.into(), account: None };
        serde_json::from_value(self.c.call(call).await.unwrap()).unwrap()
    }
    fn bringing(&self, program: &str, ids: &[&str]) -> Call {
        Call::ImportBring {
            folder: self.folder(),
            program: program.into(),
            account: None,
            ids: ids.iter().map(|i| (*i).to_owned()).collect(),
            access: Access::Work,
            trust: true,
        }
    }
    async fn bring(&mut self, program: &str, ids: &[&str]) -> Vec<Brought> {
        let call = self.bringing(program, ids);
        serde_json::from_value(self.c.call(call).await.unwrap()).unwrap()
    }
    async fn original(&mut self, s: &SessionId) -> Option<OriginalState> {
        let v = self.c.call(Call::ImportOriginal { session: s.clone() }).await.unwrap();
        serde_json::from_value::<Option<Original>>(v).unwrap().map(|o| o.state)
    }
    async fn sessions(&mut self) -> Vec<SessionInfo> {
        serde_json::from_value(self.c.call(Call::list()).await.unwrap()).unwrap()
    }
    async fn audit(&mut self) -> Vec<axiom_policy::audit::Entry> {
        let call = Call::Audit { after: 0, limit: 100, session: None, before: None };
        serde_json::from_value(self.c.call(call).await.unwrap()).unwrap()
    }
}

fn person(cwd: &str, minute: u32, text: &str) -> Value {
    json!({"type": "user", "cwd": cwd, "sessionId": "x", "uuid": "u",
        "timestamp": format!("2026-11-02T10:{minute:02}:00.000Z"),
        "message": {"role": "user", "content": text}})
}
fn agent(minute: u32, blocks: Value) -> Value {
    json!({"type": "assistant", "timestamp": format!("2026-11-02T10:{minute:02}:30.000Z"),
        "message": {"role": "assistant", "model": "claude-opus-5-5", "content": blocks}})
}
fn talk(cwd: &str) -> Vec<Value> {
    vec![
        json!({"type": "summary", "summary": "x"}),
        person(cwd, 1, &format!("Mend the parser. The key is sk-ant-{}", "a1".repeat(20))),
        agent(1, json!([{"type": "thinking", "thinking": "SECRET THOUGHT"}])),
        agent(
            2,
            json!([{"type": "text", "text": "I look at it."},
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "cat .env"}}]),
        ),
        json!({"type": "user", "timestamp": "2026-11-02T10:02:40.000Z", "message": {"role": "user",
            "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "TOOL OUTPUT"}]}}),
        agent(3, json!([{"type": "text", "text": "It is mended."}])),
        person(cwd, 9, "Thanks"),
        json!({"type": "custom-title", "customTitle": "Parser, mended", "sessionId": "x"}),
    ]
}

fn shape(all: &[Body]) -> Vec<String> {
    let mut kinds = std::collections::HashMap::new();
    let mut out = Vec::new();
    for b in all {
        match b {
            Body::ItemStarted { item, kind, name, args, .. } => {
                assert_eq!(*args, None);
                kinds.insert(item.clone(), (*kind, name.clone()));
            }
            Body::ItemEnded { item, text, .. } => {
                let (kind, name) = &kinds[item];
                out.push(format!("{kind:?} {name}{text}"));
            }
            Body::RunStarted { .. } => out.push("run".into()),
            _ => {}
        }
    }
    out
}

#[tokio::test]
async fn one_is_found_chosen_and_becomes_a_session_that_is_labelled() {
    let mut t = T::new().await;
    let cwd = t.folder();
    t.write(ONE, &talk(&cwd));
    let l = t.look("claude").await;
    assert!(l.whole);
    let [one] = &l.conversations[..] else { panic!("{l:?}") };
    assert_eq!((one.id.as_str(), one.title.as_str()), (ONE, "Parser, mended"));
    assert_eq!((one.at, one.session.clone()), (1_793_613_600_000 + 9 * 60_000, None));
    // Looking brings nothing in.
    assert!(t.sessions().await.is_empty());

    let got = t.bring("claude", &[ONE, TWO]).await;
    let s = got[0].session.clone().unwrap();
    assert_eq!((got[0].before, &got[0].why), (false, &None));
    assert_eq!(got[1].session, None);
    assert!(got[1].why.as_ref().unwrap().contains("not there"), "{got:?}");

    let all = history(&t.f, &s);
    let Body::SessionCreated { title, workspace } = &all[0] else { panic!() };
    assert_eq!((title.as_str(), workspace.as_deref()), ("Parser, mended", Some(cwd.as_str())));
    let Body::SessionBrought(from) = &all[3] else { panic!("{:?}", all[3]) };
    assert_eq!((from.program.as_str(), from.id.as_str()), ("claude", ONE));
    // The label is of all there is.
    assert_eq!(from.until, all.len() as u64);
    assert_eq!(from.left, LeftOut { secrets: 1, ..LeftOut::default() });
    assert_eq!(
        shape(&all),
        [
            "run",
            "Prompt Mend the parser. The key is (secret)",
            "Prose I look at it.",
            "Tool Bash",
            "Prose It is mended.",
            "run",
            "Prompt Thanks"
        ]
    );
    // Neither usage nor approvals, and nothing of what is never kept.
    assert!(!all.iter().any(|b| matches!(b, Body::Usage { .. } | Body::RequestOpened { .. })));
    let text = serde_json::to_string(&all).unwrap();
    for no in ["TOOL OUTPUT", "SECRET THOUGHT", ".env", "sk-ant"] {
        assert!(!text.contains(no), "{no}");
    }
    let info = &t.sessions().await[0];
    assert_eq!((info.running, info.created), (false, 1_793_613_600_000 + 60_000));
    assert_eq!(info.updated, 1_793_613_600_000 + 9 * 60_000);
    assert_eq!(t.c.call(Call::Waiting {}).await.unwrap(), json!([]));

    // Again: the same, and nothing is written twice.
    let again = t.bring("claude", &[ONE]).await;
    assert_eq!((again[0].session.clone(), again[0].before), (Some(s.clone()), true));
    assert_eq!((t.sessions().await.len(), history(&t.f, &s).len()), (1, all.len()));
    assert_eq!(t.look("claude").await.conversations[0].session, Some(s.clone()));

    // All of it is on record, before it was done, and the chain holds.
    let log = t.audit().await;
    assert!(log.iter().all(|e| e.tool == "import" && e.rules == ["a person"]));
    let said: Vec<_> = log.iter().map(|e| e.subject.clone()).collect();
    assert!(said[0].starts_with("look for Claude Code's") && said[1].ends_with(ONE), "{said:?}");
    assert_eq!(log[1].session, s);
    // What could not be read was on record before it was tried.
    assert!(said[2].ends_with(TWO), "{said:?}");
    assert_eq!(axiom_policy::audit::broken(&log), None);
}

/// `/w/a-b` and `/w/a/b` are one name to Claude Code: whose a file is, it says itself. What leads
/// out of its folder, is no plain file, or is not one conversation's, is not read.
#[tokio::test]
async fn whose_it_is_is_what_the_file_says_and_nothing_leads_out() {
    let mut t = T::new().await;
    let (mine, other) = (t.folder(), t.at("w/a/b").to_str().unwrap().to_owned());
    t.write(ONE, &talk(&mine));
    t.write(TWO, &talk(&other));
    let k = t.kept();
    let line = format!("{}\n", person(&mine, 1, "from outside"));
    std::fs::write(t.at("out").join("x.jsonl"), &line).unwrap();
    std::os::unix::fs::symlink(t.at("out/x.jsonl"), k.join("linked.jsonl")).unwrap();
    assert!(Command::new("mkfifo").arg(k.join("pipe.jsonl")).status().unwrap().success());
    std::fs::write(k.join("agent-12.jsonl"), &line).unwrap();
    std::fs::write(k.join("empty.jsonl"), "").unwrap();
    std::fs::write(k.join("noise.jsonl"), "{\"cwd\": 1}\nnonsense\n[]\n").unwrap();
    std::fs::create_dir(k.join("folder.jsonl")).unwrap();
    let l = t.look("claude").await;
    let ids: Vec<_> = l.conversations.iter().map(|c| c.id.as_str()).collect();
    assert_eq!((ids, l.whole), (vec![ONE], true));
    // Asked for by name all the same.
    let all = [TWO, "linked", "pipe", "agent-12", "noise", "../../x", "folder"];
    for b in t.bring("claude", &all).await {
        assert!(b.session.is_none() && b.why.is_some(), "{b:?}");
    }
    assert!(t.sessions().await.is_empty());

    // The whole folder a link that leads out: said, and nothing read.
    std::fs::remove_dir_all(&k).unwrap();
    std::os::unix::fs::symlink(t.at("out"), &k).unwrap();
    let call = Call::ImportLook { folder: mine, program: "claude".into(), account: None };
    assert!(refused(t.c.call(call).await).message.contains("leads out"));
}

#[tokio::test]
async fn what_cannot_be_asked_for_is_refused() {
    let mut t = T::new().await;
    // Never used there: nothing, and that is no error.
    assert_eq!(t.look("claude").await, Looked { whole: true, ..Looked::default() });
    let w = t.folder();
    let look = |folder: &str, program: &str, account: Option<&str>| Call::ImportLook {
        folder: folder.into(),
        program: program.into(),
        account: account.map(Into::into),
    };
    for (call, why) in [
        (look(&w, "goose", None), "Claude Code and Codex"),
        (look("w", "claude", None), "not an absolute path"),
        (look("/no/such/folder", "claude", None), "/no/such/folder"),
        (look(&w, "claude", Some("c_none")), "no such account"),
        (t.bringing("claude", &[]), "between 1 and 20"),
        (t.bringing("claude", &["x"; 21]), "between 1 and 20"),
    ] {
        let e = refused(t.c.call(call).await).message;
        assert!(e.contains(why), "{e}");
    }
    // An agent that could not be started is not made, and nothing is read for it.
    let Call::ImportBring { folder, program, account, ids, access, .. } =
        t.bringing("codex", &[ONE])
    else {
        panic!()
    };
    let call = Call::ImportBring { folder, program, account, ids, access, trust: false };
    assert!(refused(t.c.call(call).await).message.contains("folder's own settings"));
    assert!(!t.audit().await.iter().any(|e| e.subject.contains("bring in")));
}

#[tokio::test]
async fn of_codex_by_its_own_files() {
    let mut t = T::new().await;
    let w = t.folder();
    let day = t.at("home/.codex/sessions/2026/11/02");
    std::fs::create_dir_all(&day).unwrap();
    let write = |id: &str, name: &str, cwd: &str, source: Value| {
        // Its first line holds all of its instructions.
        let meta = json!({"timestamp": "2026-11-02T10:00:00.000Z", "type": "session_meta", "payload": {
            "id": id, "cwd": cwd, "source": source, "base_instructions": {"text": "x".repeat(90_000)}}});
        let at = "2026-11-02T10:01:00.000Z";
        let lines = [
            meta,
            json!({"timestamp": at, "type": "response_item", "payload": {"type": "message", "role": "user",
                "content": [{"type": "input_text", "text": "Mend it"}]}}),
            json!({"timestamp": at, "type": "event_msg", "payload": {"type": "user_message", "message": "Mend it"}}),
            json!({"timestamp": at, "type": "response_item", "payload": {"type": "message", "role": "assistant",
                "content": [{"type": "output_text", "text": "Mended."}]}}),
        ];
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(day.join(name), text).unwrap();
    };
    let named = |id: &str| format!("rollout-2026-11-02T10-00-00-{id}.jsonl");
    write(ONE, &named(ONE), &w, json!("cli"));
    write(TWO, &named(TWO), "/elsewhere", json!("cli"));
    let helper = TWO.replace('7', "8");
    write(&helper, &named(&helper), &w, json!({"subagent": "review"}));
    std::fs::write(day.join("rollout-2026-11-01T10-00-00-old.jsonl.zst"), "zstd").unwrap();
    std::fs::write(
        t.at("home/.codex/session_index.jsonl"),
        format!("{}\n", json!({"id": ONE, "thread_name": "The parser"})),
    )
    .unwrap();
    std::fs::write(t.at("home/.codex/auth.json"), "SIGN-IN").unwrap();
    let l = t.look("codex").await;
    let got: Vec<_> = l.conversations.iter().map(|c| (c.id.as_str(), c.title.as_str())).collect();
    assert_eq!((got, l.whole, l.packed), (vec![(ONE, "The parser")], true, 1));
    let b = t.bring("codex", &[ONE, &helper]).await;
    let all = history(&t.f, b[0].session.as_ref().unwrap());
    assert_eq!(shape(&all), ["run", "Prompt Mend it", "Prose Mended."]);
    assert!(b[1].session.is_none(), "{b:?}");
}

/// Its agent goes on with it by the program's own way, and a file that changed meanwhile is told of
/// before and in the run; once it goes on here, no more.
#[tokio::test]
async fn it_goes_on_and_says_if_it_went_on_elsewhere() {
    let mut t = T::new().await;
    let w = t.folder();
    let p = t.write(ONE, &talk(&w));
    let s = t.bring("claude", &[ONE]).await[0].session.clone().unwrap();
    assert_eq!(t.original(&s).await, Some(OriginalState::Same));
    let gone = p.with_extension("away");
    std::fs::rename(&p, &gone).unwrap();
    assert_eq!(t.original(&s).await, Some(OriginalState::Gone));
    std::fs::rename(&gone, &p).unwrap();
    let mut more = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
    std::io::Write::write_all(&mut more, b"{\"type\":\"user\"}\n").unwrap();
    assert_eq!(t.original(&s).await, Some(OriginalState::Changed));

    let script = [
        json!({"hear": {"type": "control_request", "request": {"subtype": "initialize"}}}),
        json!({"say": {"type": "control_response", "response": {"subtype": "success", "request_id": "axiom-1", "response": {}}}}),
        json!({"hear": {"type": "user"}}),
        json!({"say": {"type": "result", "subtype": "success", "is_error": false, "session_id": ONE}}),
    ];
    let text: String = script.iter().map(|v| format!("{v}\n")).collect();
    std::fs::write(t.at("bin/script.jsonl"), text).unwrap();
    let after = history(&t.f, &s);
    let agent = after
        .iter()
        .find_map(|b| match b {
            Body::AgentAdded { agent, .. } => Some(agent.clone()),
            _ => None,
        })
        .unwrap();
    let follow = Call::Follow { session: s.clone(), after: after.len() as u64 };
    t.c.call(follow).await.unwrap();
    let say = |text: &str| Call::Prompt {
        session: s.clone(),
        agent: agent.clone(),
        text: text.into(),
        key: None,
        when: None,
        with: Vec::new(),
    };
    t.c.call(say("Go on")).await.unwrap();
    let (subject, notices, ended) = until_ended(&mut t, &s).await;
    // By the program's own way, with its own whole history.
    assert!(subject.contains(&format!("--resume {ONE}")), "{subject}");
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].contains("went on in Claude Code"), "{notices:?}");
    assert_eq!(ended.0, Outcome::Completed, "{ended:?}");
    // It is written to from here now.
    assert_eq!(t.original(&s).await, None);
}

/// Two windows bring in the same at the same time: one session, and one of them made it.
#[tokio::test]
async fn two_that_bring_in_the_same_at_once_get_one() {
    let t = T::new().await;
    let w = t.folder();
    let many: Vec<Value> = (0..300).map(|n| person(&w, n % 60, &"word ".repeat(400))).collect();
    let ids = ["c1", "c2", "c3", "c4", "c5"];
    for id in ids {
        t.write(id, &many);
    }
    let one = async || {
        let mut c = t.f.client().await;
        let v = c.call(t.bringing("claude", &ids)).await.unwrap();
        serde_json::from_value::<Vec<Brought>>(v).unwrap()
    };
    let (a, b, c) = tokio::join!(one(), one(), one());
    for (n, x) in a.iter().enumerate() {
        let of = [x, &b[n], &c[n]];
        assert!(of.iter().all(|o| o.session.is_some() && o.session == x.session), "{of:?}");
        assert_eq!(of.iter().filter(|o| !o.before).count(), 1, "{of:?}");
    }
    assert_eq!(journal(&t.f).sessions(100, 0).unwrap().len(), ids.len());
}

/// Another account of a program has its own folder: what it holds is another conversation, even under
/// the same name. An agent that is given another account lets go of the file it was read from.
#[tokio::test]
async fn each_account_has_its_own() {
    let mut t = T::new().await;
    let w = t.folder();
    t.write(ONE, &talk(&w));
    let add = Call::ConnectionAdd {
        name: "Work".into(),
        provider: "claude-code".into(),
        url: None,
        secret: None,
    };
    let v = t.c.call(add).await.unwrap();
    let work = v["connection"].as_str().unwrap().to_owned();
    let kept = t.f.paths.data.join("accounts").join(&work).join("projects");
    let look = Call::ImportLook {
        folder: w.clone(),
        program: "claude".into(),
        account: Some(work.clone()),
    };
    let l: Looked = serde_json::from_value(t.c.call(look.clone()).await.unwrap()).unwrap();
    assert!(l.conversations.is_empty(), "the first account's are not shown: {l:?}");
    let first = t.bring("claude", &[ONE]).await[0].session.clone().unwrap();
    let there = kept.join(t.kept().file_name().unwrap());
    std::fs::create_dir_all(&there).unwrap();
    std::fs::write(
        there.join(format!("{ONE}.jsonl")),
        format!("{}\n", person(&w, 5, "Of the other account")),
    )
    .unwrap();
    let l: Looked = serde_json::from_value(t.c.call(look).await.unwrap()).unwrap();
    assert_eq!(l.conversations.len(), 1);
    assert_eq!(l.conversations[0].session, None, "that is not the first account's");
    let Call::ImportBring { folder, program, ids, access, trust, .. } =
        t.bringing("claude", &[ONE])
    else {
        panic!()
    };
    let call =
        Call::ImportBring { folder, program, account: Some(work.clone()), ids, access, trust };
    let got: Vec<Brought> = serde_json::from_value(t.c.call(call).await.unwrap()).unwrap();
    let second = got[0].session.clone().unwrap();
    assert!(second != first && !got[0].before);
    assert_eq!(shape(&history(&t.f, &second)), ["run", "Prompt Of the other account"]);

    let (agent, _) = journal(&t.f).agents(&second).unwrap().remove(0);
    assert_eq!(t.original(&second).await, Some(OriginalState::Same));
    let set = Call::AgentSet {
        session: second.clone(),
        agent,
        execution: Some(Execution { harness: "claude".into(), ..Execution::default() }),
        access: None,
    };
    t.c.call(set).await.unwrap();
    assert_eq!(t.original(&second).await, None);
}

/// What a person gave the program as secret is in no list and in no journal, however it looks.
#[tokio::test]
async fn what_the_program_was_given_as_secret_is_taken_out() {
    let mut t = T::new().await;
    let w = t.folder();
    let secret = "correct horse battery";
    let set = Call::ProgramSet {
        harness: Some("claude".into()),
        account: None,
        name: None,
        path: Some(t.at("bin/claude").to_str().unwrap().into()),
        args: vec![],
        vars: vec![VarSet {
            name: "WIKI_TOKEN".into(),
            value: Some(SecretText(secret.into())),
            secret: true,
        }],
    };
    t.c.call(set).await.unwrap();
    t.write(
        ONE,
        &[
            person(&w, 1, &format!("Use {secret} for the wiki")),
            agent(2, json!([{"type": "text", "text": format!("I use {secret}.")}])),
        ],
    );
    let l = t.look("claude").await;
    assert_eq!(l.conversations[0].title, "Use (secret) for the wiki");
    let s = t.bring("claude", &[ONE]).await[0].session.clone().unwrap();
    let all = history(&t.f, &s);
    assert!(!serde_json::to_string(&all).unwrap().contains("horse"));
    let from = all.iter().find_map(|b| match b {
        Body::SessionBrought(from) => Some(from.left.secrets),
        _ => None,
    });
    assert_eq!(from, Some(2));
    assert_eq!(t.sessions().await[0].title, "Use (secret) for the wiki");
}

/// A program writes down what it was started for here as well: that is no earlier conversation, and a
/// second session of it would be a second that writes to it.
#[tokio::test]
async fn one_that_goes_on_here_is_not_brought_in_beside_itself() {
    let mut t = T::new().await;
    let w = t.folder();
    t.write(ONE, &talk(&w));
    let s = t.bring("claude", &[ONE]).await[0].session.clone().unwrap();
    // It goes on under another name, and that is what its agent holds from then on.
    let script = [
        json!({"hear": {"type": "control_request", "request": {"subtype": "initialize"}}}),
        json!({"say": {"type": "control_response", "response": {"subtype": "success", "request_id": "axiom-1", "response": {}}}}),
        json!({"hear": {"type": "user"}}),
        json!({"say": {"type": "result", "subtype": "success", "is_error": false, "session_id": TWO}}),
    ];
    let text: String = script.iter().map(|v| format!("{v}\n")).collect();
    std::fs::write(t.at("bin/script.jsonl"), text).unwrap();
    let all = history(&t.f, &s);
    let agent = all
        .iter()
        .find_map(|b| match b {
            Body::AgentAdded { agent, .. } => Some(agent.clone()),
            _ => None,
        })
        .unwrap();
    t.c.call(Call::Follow { session: s.clone(), after: all.len() as u64 }).await.unwrap();
    let say = Call::Prompt {
        session: s.clone(),
        agent,
        text: "Go on".into(),
        key: None,
        when: None,
        with: Vec::new(),
    };
    t.c.call(say).await.unwrap();
    assert_eq!(until_ended(&mut t, &s).await.2.0, Outcome::Completed);
    quiet(&mut t.c).await;
    t.write(TWO, &talk(&w));
    let l = t.look("claude").await;
    assert_eq!(l.conversations.len(), 2);
    assert!(l.conversations.iter().all(|c| c.session.as_ref() == Some(&s)), "{l:?}");
    let got = t.bring("claude", &[TWO]).await;
    assert_eq!((got[0].session.as_ref(), got[0].before), (Some(&s), true), "{got:?}");
    assert_eq!(t.sessions().await.len(), 1);
}

/// A program that does not have it any more: that is said, and the next begins anew.
#[tokio::test]
async fn one_the_program_has_lost_begins_anew() {
    let mut t = T::new().await;
    let w = t.folder();
    t.write(ONE, &talk(&w));
    let s = t.bring("claude", &[ONE]).await[0].session.clone().unwrap();
    let init = [
        json!({"hear": {"type": "control_request", "request": {"subtype": "initialize"}}}),
        json!({"say": {"type": "control_response", "response": {"subtype": "success", "request_id": "axiom-1", "response": {}}}}),
        json!({"hear": {"type": "user"}}),
    ];
    let write = |t: &T, end: Value| {
        let text: String = init.iter().chain([&end]).map(|v| format!("{v}\n")).collect();
        std::fs::write(t.at("bin/script.jsonl"), text).unwrap();
    };
    write(
        &t,
        json!({"say": {"type": "result", "subtype": "error_during_execution", "is_error": true,
            "session_id": ONE, "errors": [format!("No conversation found with session ID: {ONE}")]}}),
    );
    let all = history(&t.f, &s);
    let agent = all
        .iter()
        .find_map(|b| match b {
            Body::AgentAdded { agent, .. } => Some(agent.clone()),
            _ => None,
        })
        .unwrap();
    t.c.call(Call::Follow { session: s.clone(), after: all.len() as u64 }).await.unwrap();
    let say = Call::Prompt {
        session: s.clone(),
        agent,
        text: "Go on".into(),
        key: None,
        when: None,
        with: Vec::new(),
    };
    t.c.call(say.clone()).await.unwrap();
    let (_, _, (outcome, error)) = until_ended(&mut t, &s).await;
    assert_eq!(outcome, Outcome::Failed);
    assert!(error.unwrap().contains("begins anew"));
    quiet(&mut t.c).await;
    write(&t, json!({"say": {"type": "result", "subtype": "success", "is_error": false}}));
    t.c.call(say).await.unwrap();
    let (subject, notices, ended) = until_ended(&mut t, &s).await;
    assert!(!subject.contains("--resume"), "{subject}");
    assert!(notices.iter().any(|n| n.contains("begins anew")), "{notices:?}");
    assert_eq!(ended.0, Outcome::Completed, "{ended:?}");
}

/// Allows the start, and gathers what is said until the run ends.
async fn until_ended(t: &mut T, s: &SessionId) -> (String, Vec<String>, (Outcome, Option<String>)) {
    let (mut subject, mut notices, mut open) = (String::new(), vec![], vec![]);
    loop {
        let m = t.c.next_within(Duration::from_secs(30)).await.unwrap().expect("more");
        let Message::Events { events, .. } = m else { continue };
        for e in events {
            match e.body {
                Body::RequestOpened { request, digest, subject: x, .. } => {
                    subject = x;
                    let call = Call::Answer {
                        session: s.clone(),
                        request,
                        answer: Answer::Once,
                        digest,
                        words: None,
                    };
                    t.c.call(call).await.unwrap();
                }
                Body::ItemStarted { item, kind: ItemKind::Notice, .. } => open.push(item),
                Body::ItemEnded { item, text, .. } if open.contains(&item) => notices.push(text),
                Body::RunEnded { outcome, error, .. } => {
                    return (subject, notices, (outcome, error));
                }
                _ => {}
            }
        }
    }
}

/// `kill -9` while they are brought in: each is there whole, or not at all, and asked for again all
/// of them are.
#[tokio::test]
async fn a_host_that_is_killed_leaves_all_of_one_or_nothing() {
    let f = fixture();
    let home = f.dir.path().join("home");
    let w = f.dir.path().join("w");
    let bin = home.join(".local/bin");
    for d in [&w, &bin] {
        std::fs::create_dir_all(d).unwrap();
    }
    let program = bin.join("claude");
    std::fs::copy(FAKE, &program).unwrap();
    let folder = std::fs::canonicalize(&w).unwrap().to_str().unwrap().to_owned();
    let name: String =
        folder.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let k = home.join(".claude/projects").join(name);
    std::fs::create_dir_all(&k).unwrap();
    let ids: Vec<String> = (0..12).map(|n| format!("c{n:02}")).collect();
    let long = "word ".repeat(2000);
    let lines: String = (0..60)
        .map(|n| {
            let p = person(&folder, n % 60, &long);
            format!("{p}\n{}\n", agent(n % 60, json!([{"type": "text", "text": long}])))
        })
        .collect();
    for id in &ids {
        std::fs::write(k.join(format!("{id}.jsonl")), &lines).unwrap();
    }
    let call = Call::ImportBring {
        folder,
        program: "claude".into(),
        account: None,
        ids: ids.clone(),
        access: Access::Work,
        trust: true,
    };
    let host = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_axiom-host"));
        c.env("HOME", &home).env("PATH", "/usr/bin:/bin");
        c
    };
    let mut whole = None;
    let mut between = 0;
    for (there, wait) in [(0, 5), (0, 80), (1, 0), (3, 10), (6, 40)] {
        let mut p = spawn_as(&f, &mut host());
        let mut c = f.client().await;
        // Where programs usually are is this home; it is named, so that no other is taken.
        let set = Call::ProgramSet {
            harness: Some("claude".into()),
            account: None,
            name: None,
            path: Some(program.to_str().unwrap().into()),
            args: vec![],
            vars: vec![],
        };
        c.call(set).await.unwrap();
        let call = call.clone();
        let asked = tokio::spawn(async move { c.call(call).await });
        // When so many are there, and in the middle of the next.
        let until = Instant::now() + LONG;
        while journal(&f).sessions(100, 0).map_or(0, |s| s.len()) < there {
            assert!(Instant::now() < until, "they come");
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        tokio::time::sleep(Duration::from_millis(wait)).await;
        p.0.kill().unwrap();
        p.0.wait().unwrap();
        let _ = asked.await;
        let j = journal(&f);
        let all = j.sessions(100, 0).unwrap();
        between += usize::from(!all.is_empty() && all.len() < ids.len());
        for s in all {
            let events = j.read(&s.id, 0, usize::MAX).unwrap();
            assert_eq!((events.len() as u64, s.running), (s.last_seq, false));
            assert_eq!(*whole.get_or_insert(events.len()), events.len());
            assert_eq!(j.agents(&s.id).unwrap().len(), 1);
        }
        drop(j);
    }
    let _p = spawn_as(&f, &mut host());
    let mut c = f.client().await;
    let got: Vec<Brought> = serde_json::from_value(c.call(call).await.unwrap()).unwrap();
    assert!(got.iter().all(|b| b.session.is_some() && b.why.is_none()), "{got:?}");
    let all: Vec<SessionInfo> =
        serde_json::from_value(c.call(Call::list()).await.unwrap()).unwrap();
    assert_eq!(all.len(), ids.len());
    assert!(between > 0, "it was killed in between");
}
