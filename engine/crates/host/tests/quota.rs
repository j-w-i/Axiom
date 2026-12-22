//! What a program says of its account's plan and of how full its context is, through the real socket.
//! The programs play scripts (`harness/tests/fake`): no real harness is run.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use axiom_host::{Config, client::Client};
use axiom_proto::*;
use serde_json::{Value, json};

use crate::common;
use common::*;

const FAKE: &str = env!("CARGO_BIN_EXE_host-fake-agent");
const HOUR: u64 = 3600;

struct T {
    f: Fixture,
    c: Client,
    s: SessionId,
    /// Changes of accounts' limits it was told of.
    pushed: u32,
}

impl T {
    async fn new() -> Self {
        let f = fixture();
        std::fs::create_dir(f.dir.path().join("w")).unwrap();
        std::fs::create_dir(f.dir.path().join("home")).unwrap();
        for name in ["claude", "codex"] {
            let d = f.dir.path().join(name);
            std::fs::create_dir(&d).unwrap();
            std::fs::copy(FAKE, d.join(name)).unwrap();
        }
        let mut c = Self::host(&f).await;
        let w = f.dir.path().join("w").to_str().unwrap().to_owned();
        let call = Call::SessionCreate { title: "S".into(), workspace: Some(w) };
        let s = SessionId(c.call(call).await.unwrap()["session"].as_str().unwrap().into());
        c.call(Call::Follow { session: s.clone(), after: 0 }).await.unwrap();
        Self { f, c, s, pushed: 0 }
    }
    async fn host(f: &Fixture) -> Client {
        let mut c = Config::new(f.paths.clone());
        c.home = Some(f.dir.path().join("home"));
        c.programs = Some(vec![f.dir.path().join("claude"), f.dir.path().join("codex")]);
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
        self.c = Self::host(&self.f).await;
    }
    fn script(&self, program: &str, all: &[Value]) {
        let text: String = all.iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(self.f.dir.path().join(program).join("script.jsonl"), text).unwrap();
    }
    async fn agent(&mut self, harness: &str, connection: Option<&str>) -> AgentId {
        let execution = Execution {
            harness: harness.into(),
            connection: connection.map(str::to_owned),
            ..Execution::default()
        };
        let call = Call::AgentAdd {
            session: self.s.clone(),
            name: "Lead".into(),
            execution,
            access: Access::Work,
            trust: true,
            apart: false,
        };
        AgentId(self.c.call(call).await.unwrap()["agent"].as_str().unwrap().into())
    }
    /// Says something, allows whatever is asked, and gives what came of it, to the end of the run.
    async fn run(&mut self, a: &AgentId, text: &str) -> Vec<Body> {
        let (session, agent) = (self.s.clone(), a.clone());
        let call = Call::Prompt {
            session,
            agent,
            text: text.into(),
            key: None,
            when: None,
            with: Vec::new(),
        };
        self.c.call(call).await.unwrap();
        let mut all = Vec::new();
        loop {
            match self.c.next_within(Duration::from_secs(30)).await.unwrap() {
                None => panic!("nothing more after {all:#?}"),
                Some(Message::Limits { .. }) => self.pushed += 1,
                Some(Message::Events { events, .. }) => {
                    for e in events {
                        if let Body::RequestOpened { request, digest, .. } = &e.body {
                            let call = Call::Answer {
                                session: self.s.clone(),
                                request: request.clone(),
                                answer: Answer::Once,
                                digest: digest.clone(),
                                words: None,
                            };
                            self.c.call(call).await.unwrap();
                        }
                        let over = matches!(e.body, Body::RunEnded { .. });
                        all.push(e.body);
                        if over {
                            return all;
                        }
                    }
                }
                Some(_) => {}
            }
        }
    }
    async fn limits(&mut self) -> Vec<AccountLimits> {
        serde_json::from_value(self.c.call(Call::AccountLimits {}).await.unwrap()).unwrap()
    }
    async fn waits(&mut self) -> Waits {
        for _ in 0..100 {
            let v = self.c.call(Call::Waiting {}).await.unwrap();
            let all: Vec<Waits> = serde_json::from_value(v).unwrap();
            if let Some(w) = all.into_iter().next() {
                return w;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("nobody waits")
    }
}

fn soon(hours: u64) -> u64 {
    now_ms() / 1000 + hours * HOUR
}

fn notices(all: &[Body]) -> Vec<String> {
    let of: Vec<&ItemId> = all
        .iter()
        .filter_map(|b| match b {
            Body::ItemStarted { item, kind: ItemKind::Notice, .. } => Some(item),
            _ => None,
        })
        .collect();
    all.iter()
        .filter_map(|b| match b {
            Body::ItemEnded { item, text, .. } if of.contains(&item) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn contexts(all: &[Body]) -> Vec<(Option<u64>, Option<u64>, Provenance)> {
    all.iter()
        .filter_map(|b| match b {
            Body::AgentContext { used, window, provenance, .. } => {
                Some((*used, *window, *provenance))
            }
            _ => None,
        })
        .collect()
}

// Claude Code.

fn claude(turns: &[Vec<Value>]) -> Vec<Value> {
    let mut all = vec![
        json!({"hear": {"type": "control_request", "request": {"subtype": "initialize"}}, "as": "i"}),
        json!({"say": {"type": "control_response", "response": {"subtype": "success", "request_id": "$i/request_id", "response": {"commands": [], "models": []}}}}),
    ];
    for t in turns {
        all.push(json!({"hear": {"type": "user"}, "as": "p"}));
        all.extend_from_slice(t);
    }
    all
}
fn limit(status: &str, kind: &str, used: Option<f64>, resets: Option<u64>) -> Value {
    let mut i = json!({"status": status, "rateLimitType": kind});
    if let Some(u) = used {
        i["utilization"] = json!(u);
    }
    if let Some(r) = resets {
        i["resetsAt"] = json!(r);
    }
    json!({"say": {"type": "rate_limit_event", "rate_limit_info": i}})
}
fn assistant(id: &str, tokens: u64, parent: Option<&str>) -> Value {
    json!({"say": {"type": "assistant", "parent_tool_use_id": parent, "message": {"id": id, "model": "claude-opus-5-5",
        "content": [{"type": "text", "text": id}], "usage": {"input_tokens": tokens, "output_tokens": 0}}}})
}
fn end() -> Value {
    json!({"say": {"type": "result", "subtype": "success", "is_error": false, "result": "x", "user_message_uuids": ["$p/uuid"],
        "usage": {"input_tokens": 1}, "modelUsage": {"claude-opus-5-5": {"contextWindow": 200_000}}}})
}
fn fails(error: &str, words: &str) -> [Value; 2] {
    [
        json!({"say": {"type": "assistant", "parent_tool_use_id": null, "error": error, "message": {"id": "e", "content": []}}}),
        json!({"say": {"type": "result", "subtype": "success", "is_error": true, "result": words, "user_message_uuids": ["$p/uuid"]}}),
    ]
}

/// A limit is the account's: kept by it, told to a window, and there after a restart with its age.
#[tokio::test]
async fn how_much_of_a_plan_is_used_is_kept_by_account() {
    let mut t = T::new().await;
    assert_eq!(t.limits().await, []);
    let (hours, week) = (soon(2), soon(100));
    t.script(
        "claude",
        &claude(&[
            vec![
                limit("allowed_warning", "five_hour", Some(0.91), Some(hours)),
                limit("allowed", "seven_day", Some(0.95), Some(week)),
                // Neither another percent nor the other's turn makes either new.
                limit("allowed_warning", "five_hour", Some(0.92), Some(hours)),
                limit("allowed", "seven_day", None, None),
                end(),
            ],
            vec![limit("allowed_warning", "five_hour", Some(0.93), None), end()],
        ]),
    );
    let own = t.agent("claude", None).await;
    let all = t.run(&own, "go").await;
    let said = notices(&all);
    assert_eq!(said.len(), 2, "{said:?}");
    let first = "Claude Code: 91 % of its plan is used (5 hours). It resets in ";
    assert!(said[0].starts_with(first), "{said:?}");
    assert!(said[1].contains("95 %") && said[1].contains("(week)"), "{said:?}");
    assert!(notices(&t.run(&own, "more").await).is_empty());
    assert!(t.pushed > 0, "a window is told that they changed");
    // On the drive while it runs: a host that is killed has not lost them.
    let file = t.f.paths.data.join("quota.json");
    for _ in 0..500 {
        if file.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(file.exists());

    // Another account of the same program has its own.
    let call = Call::ConnectionAdd {
        name: "Work".into(),
        provider: "claude-code".into(),
        url: None,
        secret: None,
    };
    let work = t.c.call(call).await.unwrap()["connection"].as_str().unwrap().to_owned();
    t.script(
        "claude",
        &claude(&[vec![limit("allowed", "five_hour", Some(0.1), Some(hours)), end()]]),
    );
    let other = t.agent("claude", Some(&work)).await;
    assert!(notices(&t.run(&other, "go").await).is_empty());
    let all = t.limits().await;
    let shares = |a: &AccountLimits| -> Vec<(String, Option<f64>, Option<u64>)> {
        a.windows.iter().map(|w| (w.name.clone(), w.used, w.resets_at)).collect()
    };
    assert_eq!((all[0].connection.as_deref(), all[1].connection.as_ref()), (None, Some(&work)));
    assert_eq!(
        shares(&all[0]),
        [
            ("5 hours".into(), Some(0.93), Some(hours * 1000)),
            ("week".into(), Some(0.95), Some(week * 1000)),
        ]
    );
    assert_eq!(shares(&all[1]), [("5 hours".into(), Some(0.1), Some(hours * 1000))]);
    assert_eq!(all[0].windows[0].minutes, Some(300));

    t.restart().await;
    assert_eq!(t.limits().await, all, "as they were, and as old as they are");
    t.c.call(Call::ConnectionRemove { connection: work }).await.unwrap();
    assert_eq!(t.limits().await, all[..1]);
}

/// Its program may still be at work, and say more of what nobody has any more.
#[tokio::test]
async fn an_account_that_is_gone_stays_gone() {
    let mut t = T::new().await;
    let call = Call::ConnectionAdd {
        name: "Work".into(),
        provider: "claude-code".into(),
        url: None,
        secret: None,
    };
    let work = t.c.call(call).await.unwrap()["connection"].as_str().unwrap().to_owned();
    let limit = |used| limit("allowed", "five_hour", Some(used), Some(soon(2)));
    let more = vec![limit(0.1), json!({"sleep": 1500}), limit(0.2), end()];
    t.script("claude", &claude(&[more]));
    let a = t.agent("claude", Some(&work)).await;
    let mut other = t.f.client().await;
    let leaves = async {
        for _ in 0..1000 {
            if other.call(Call::AccountLimits {}).await.unwrap() != json!([]) {
                other.call(Call::ConnectionRemove { connection: work }).await.unwrap();
                return other.call(Call::AccountLimits {}).await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("nothing was said")
    };
    let (all, left) = tokio::join!(t.run(&a, "go"), leaves);
    assert!(matches!(all.last(), Some(Body::RunEnded { outcome: Outcome::Completed, .. })));
    assert_eq!(left, json!([]));
    assert_eq!(t.limits().await, []);
}

/// A plan that is spent is known as that by a value, and never by words.
#[tokio::test]
async fn a_run_that_ends_at_a_limit_waits_as_that() {
    let mut t = T::new().await;
    let hours = soon(3);
    let turn = |before: Vec<Value>, error: &str, words: &str| -> Vec<Value> {
        before.into_iter().chain(fails(error, words)).collect()
    };
    t.script(
        "claude",
        &claude(&[
            turn(vec![], "server_error", "billing and the rate_limit are only named here"),
            // Too much at once is called the same, and is no plan's limit.
            turn(vec![], "rate_limit", "slow down"),
            // Without a share: it is said all the same.
            turn(vec![limit("rejected", "five_hour", None, Some(hours))], "rate_limit", "No more."),
            turn(vec![], "billing_error", "Pay."),
        ]),
    );
    let a = t.agent("claude", None).await;
    let stop = |all: &[Body]| match all.last() {
        Some(Body::RunEnded { outcome: Outcome::Failed, limit, .. }) => limit.clone(),
        b => panic!("{b:?}"),
    };
    for _ in 0..2 {
        assert_eq!(stop(&t.run(&a, "go").await), None);
        assert_eq!((t.waits().await.need, t.waits().await.resets_at), (Need::Failed, None));
    }
    let all = t.run(&a, "go").await;
    let at = Some(hours * 1000);
    let want = LimitStop { window: Some("5 hours".into()), resets_at: at, billing: false };
    assert_eq!(stop(&all).as_deref(), Some(&want));
    let said = notices(&all);
    let reached = "Claude Code: the limit of its plan is reached (5 hours). It resets in ";
    assert!(said.iter().any(|n| n.starts_with(reached)), "{said:?}");
    let w = t.waits().await;
    assert_eq!((w.need, w.subject.as_str(), w.resets_at), (Need::Limit, "No more.", at));
    t.restart().await;
    assert_eq!((t.waits().await.need, t.waits().await.resets_at), (Need::Limit, at));

    let after = t.c.call(Call::list()).await.unwrap()[0]["last_seq"].as_u64().unwrap();
    t.c.call(Call::Follow { session: t.s.clone(), after }).await.unwrap();
    t.script("claude", &claude(&[turn(vec![], "billing_error", "Pay.")]));
    let billing = LimitStop { billing: true, ..LimitStop::default() };
    assert_eq!(stop(&t.run(&a, "go").await).as_deref(), Some(&billing));
    let w = t.waits().await;
    assert_eq!((w.need, w.resets_at), (Need::Limit, None));
}

/// Told when it is first known and when the run ends; what lies between is not for the journal.
#[tokio::test]
async fn how_full_a_context_is() {
    let mut t = T::new().await;
    t.script(
        "claude",
        &claude(&[
            vec![
                assistant("one", 1000, None),
                assistant("two", 2000, None),
                assistant("theirs", 90_000, Some("toolu_1")),
                assistant("three", 3000, None),
                end(),
            ],
            vec![json!({"say": {"type": "system", "subtype": "compact_boundary"}}), end()],
        ]),
    );
    let a = t.agent("claude", None).await;
    let full = |used, window| (Some(used), window, Provenance::Reported);
    let all = t.run(&a, "go").await;
    assert_eq!(contexts(&all), [full(1000, None), full(3000, Some(200_000))]);
    let all = t.run(&a, "more").await;
    assert_eq!(contexts(&all), [(None, None, Provenance::Reported)]);
}

// Codex.

#[tokio::test]
async fn codex_is_asked_once_and_says_the_rest() {
    let mut t = T::new().await;
    let (hours, week) = (soon(4), soon(150));
    let window = |used: u32, minutes: u32, at: u64| json!({"usedPercent": used, "windowDurationMins": minutes, "resetsAt": at});
    t.script(
        "codex",
        &[
            json!({"hear": {"method": "initialize"}}),
            json!({"say": {"id": 0, "result": {"userAgent": "axiom/1.0.0"}}}),
            json!({"hear": {"method": "initialized"}}),
            json!({"hear": {"method": "model/list"}}),
            json!({"say": {"id": 1, "result": {"data": []}}}),
            json!({"hear": {"method": "thread/start"}, "as": "s"}),
            json!({"say": {"id": 2, "result": {"thread": {"id": "th"}, "model": "m", "approvalPolicy": "on-request",
                "approvalsReviewer": "user", "sandbox": {"type": "workspaceWrite"}}}}),
            json!({"hear": {"id": "limits", "method": "account/rateLimits/read"}}),
            json!({"say": {"id": "limits", "result": {"rateLimits": {"limitId": "codex",
                "primary": window(40, 300, hours), "secondary": window(10, 10_080, week)}}}}),
            json!({"hear": {"method": "turn/start"}}),
            json!({"say": {"id": 3, "result": {"turn": {"id": "t1"}}}}),
            json!({"say": {"method": "thread/tokenUsage/updated", "params": {"threadId": "th", "tokenUsage":
                {"last": {"totalTokens": 120}, "modelContextWindow": 400_000}}}}),
            json!({"say": {"method": "account/rateLimits/updated", "params": {"rateLimits": {"limitId": "codex",
                "rateLimitReachedType": "rate_limit_reached", "primary": {"usedPercent": 100}}}}}),
            json!({"say": {"method": "turn/completed", "params": {"threadId": "th", "turn": {"id": "t1", "status": "failed",
                "error": {"message": "no more", "codexErrorInfo": "usageLimitExceeded"}}}}}),
        ],
    );
    let a = t.agent("codex", None).await;
    let all = t.run(&a, "go").await;
    assert_eq!(contexts(&all), [(Some(120), Some(400_000), Provenance::Estimated)]);
    let Some(Body::RunEnded { limit: Some(l), .. }) = all.last() else { panic!("{all:#?}") };
    let at = Some(hours * 1000);
    assert_eq!((l.window.as_deref(), l.resets_at), (Some("5 hours"), at));
    let known = t.limits().await;
    let of: Vec<_> =
        known[0].windows.iter().map(|w| (w.name.as_str(), w.used, w.reached)).collect();
    assert_eq!(of, [("5 hours", Some(1.0), true), ("week", Some(0.1), false)]);
}
