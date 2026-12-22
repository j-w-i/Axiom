#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::*;
use crate::test::{Desk, site, start};

type D = Desk<Codex>;

fn desk(a: Access) -> D {
    D::new(Codex::new(&site(), Some(start(a))))
}
fn note(method: &str, mut params: Value) -> Value {
    if params.get("threadId").is_none() {
        params["threadId"] = json!("th");
    }
    json!({"method": method, "params": params})
}
fn reply(id: u64, result: Value) -> Value {
    json!({"id": id, "result": result})
}
fn fault(id: u64) -> Value {
    json!({"id": id, "error": {"code": -32600, "message": "words"}})
}
fn thread(sandbox: &str) -> Value {
    json!({"thread": {"id": "th", "cliVersion": "1.2.3"}, "model": "m1", "sandbox": {"type": sandbox}, "approvalPolicy": "on-request", "approvalsReviewer": "user"})
}
fn until_thread(d: &mut D) -> Value {
    d.hear(reply(0, json!({"userAgent": "axiom/0.1 (macOS) codex/1.2.3 x", "codexHome": "/h"})));
    d.hear(reply(1, json!({"data": []})));
    d.sent().pop().unwrap()
}
fn ready() -> D {
    let mut d = desk(Access::Work);
    until_thread(&mut d);
    d.hear(reply(2, thread("workspaceWrite")));
    assert_eq!(d.told(), ["ready th codex app-server"]);
    d.sent();
    d
}
fn at_work() -> D {
    let mut d = ready();
    d.prompt("go").unwrap();
    d.sent();
    d.hear(reply(
        3,
        json!({"turn": {"id": "t1", "status": "inProgress", "items": [], "error": null}}),
    ));
    d.told();
    d
}
fn started(item: Value) -> Value {
    note("item/started", json!({"turnId": "t1", "startedAtMs": 1, "item": item}))
}
fn completed(item: Value) -> Value {
    note("item/completed", json!({"turnId": "t1", "completedAtMs": 2, "item": item}))
}

#[test]
fn its_first_words() {
    let mut d = desk(Access::Work);
    let v = d.one();
    assert_eq!(v["method"], "initialize");
    assert!(v.get("jsonrpc").is_none());
    assert_eq!(v["params"]["clientInfo"]["name"], "axiom");
    assert_eq!(v["params"]["capabilities"], json!({"experimentalApi": false}));
    d.hear(reply(0, json!({"userAgent": "x"})));
    let all = d.sent();
    assert_eq!(all[0], json!({"method": "initialized", "params": {}}));
    assert_eq!(all[1]["method"], "model/list");
    d.hear(reply(1, json!({"data": [
        {"id": "i", "model": "m1", "displayName": "M", "defaultReasoningEffort": "high",
            "supportedReasoningEfforts": [{"reasoningEffort": "low"}, {"reasoningEffort": "high"}]},
        {"id": "m2", "defaultReasoningEffort": "max", "supportedReasoningEfforts": [{"reasoningEffort": "low"}]},
        {"x": 1}]})));
    let v = d.one();
    assert_eq!(v["method"], "thread/start");
    d.hear(reply(2, thread("workspaceWrite")));
    let e = d.events();
    let Event::Ready(r) = &e[0] else { panic!("{e:?}") };
    assert_eq!(
        (r.session.as_str(), r.model.as_deref(), r.version.as_deref()),
        ("th", Some("m1"), Some("1.2.3"))
    );
    let Names::Of(m) = &r.caps.models else { panic!() };
    assert_eq!((m[0].id.as_str(), m[0].label.as_deref(), m[0].efforts.len()), ("m1", Some("M"), 2));
    assert_eq!((m.len(), m[1].id.as_str()), (2, "m2"));
    // The one it begins with, if it is one it takes.
    assert_eq!(
        (m[0].default_effort.as_deref(), m[1].default_effort.as_deref()),
        (Some("high"), None)
    );
    let Names::Of(e) = &r.caps.efforts else { panic!() };
    assert_eq!(e.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["low", "high"]);
}

#[test]
fn what_it_may_do_is_said_with_every_thread() {
    for (a, sandbox, runs) in [
        (Access::Read, "read-only", "readOnly"),
        (Access::Ask, "read-only", "readOnly"),
        (Access::Work, "workspace-write", "workspaceWrite"),
    ] {
        for resume in [None, Some("old")] {
            let mut s = start(a);
            (s.model, s.resume) = (Some("m".into()), resume.map(String::from));
            let mut d = D::new(Codex::new(&site(), Some(s)));
            let v = until_thread(&mut d);
            let p = &v["params"];
            assert_eq!(
                v["method"],
                if resume.is_some() { "thread/resume" } else { "thread/start" }
            );
            assert_eq!(p["sandbox"], sandbox);
            assert_eq!(p["approvalPolicy"], "on-request");
            assert_eq!(p["approvalsReviewer"], "user");
            assert_eq!(p["model"], "m");
            assert_eq!(p["cwd"], crate::test::place("w").as_str());
            assert_eq!(p.get("threadId").and_then(Value::as_str), resume);
            assert_eq!(p.get("excludeTurns").is_some(), resume.is_some());
            d.hear(reply(2, thread(runs)));
            assert_eq!(d.told(), ["ready th codex app-server"]);
        }
    }
}

#[test]
fn what_it_runs_with_is_compared_with_what_it_was_told() {
    let change = |k: &str, v: Value| {
        let mut t = thread("workspaceWrite");
        t[k] = v;
        t
    };
    for t in [
        thread("dangerFullAccess"),
        thread("externalSandbox"),
        thread("readOnly"),
        change("sandbox", json!(null)),
        change("approvalPolicy", json!("never")),
        change("approvalPolicy", json!("untrusted")),
        change("approvalPolicy", json!(null)),
        change("approvalPolicy", json!({"granular": {}})),
        change("approvalsReviewer", json!("auto_review")),
        change("approvalsReviewer", json!("guardian_subagent")),
    ] {
        let mut d = desk(Access::Work);
        until_thread(&mut d);
        d.hear(reply(2, t.clone()));
        assert_eq!(d.ends().0, Why::Boundary, "{t}");
        assert!(d.told().is_empty(), "it was never ready");
        assert_eq!(d.prompt("go"), Err(Refused::NotReady));
    }
    // An older one does not say who reviews.
    let mut d = desk(Access::Work);
    until_thread(&mut d);
    d.hear(reply(2, change("approvalsReviewer", json!(null))));
    assert!(d.end.is_none());
    let mut d = desk(Access::Read);
    until_thread(&mut d);
    d.hear(reply(2, thread("workspaceWrite")));
    assert_eq!(d.ends().0, Why::Boundary);
}

#[test]
fn what_it_refuses_at_the_start() {
    let mut d = desk(Access::Work);
    d.hear(fault(0));
    assert_eq!(d.ends(), (Why::Refused, "it would not begin: words".into()));
    let mut d = desk(Access::Work);
    until_thread(&mut d);
    d.hear(fault(2));
    assert_eq!(d.ends(), (Why::Refused, "it would not open the thread: words".into()));
    let mut d = desk(Access::Work);
    until_thread(&mut d);
    d.hear(reply(2, json!({"thread": {}, "sandbox": {"type": "workspaceWrite"}})));
    assert_eq!(d.ends().0, Why::Nonsense);
    // Its list of models is of use, and not needed.
    let mut d = desk(Access::Work);
    d.hear(reply(0, json!({})));
    d.sent();
    d.hear(fault(1));
    assert_eq!(d.one()["method"], "thread/start");
}

#[test]
fn being_asked_what_it_can_do_starts_nothing() {
    let mut d = D::new(Codex::new(&site(), None));
    d.hear(reply(0, json!({"userAgent": "axiom/0.1 (macOS) codex/1.2.3 x"})));
    d.sent();
    d.hear(reply(1, json!({"data": [{"model": "m"}]})));
    let p = d.probe.take().unwrap();
    assert!(d.sent().is_empty());
    assert!(p.caps.models.has("m") && !p.caps.models.has("n"));
    assert!(
        p.caps.resume
            && p.caps.interrupt
            && p.caps.approvals
            && p.caps.quota
            && p.caps.usage
            && p.caps.plan
    );
    assert_eq!(p.caps.steer, Steer::Yes);
    assert_eq!(p.caps.access.len(), 3);
    assert_eq!((p.name.as_deref(), p.version.as_deref()), (Some("Codex"), Some("0.1")));
    assert_eq!(version("codex 0.12"), Some("0.12".into()));
    assert_eq!(version("codex"), None);
    assert_eq!(version("1 a.b"), None);
}

#[test]
fn a_turn() {
    let mut s = start(Access::Work);
    s.effort = Some("high".into());
    let mut d = D::new(Codex::new(&site(), Some(s)));
    until_thread(&mut d);
    d.hear(reply(2, thread("workspaceWrite")));
    d.told();
    d.sent();
    assert_eq!(d.prompt("go"), Ok(Took::Began));
    let v = d.one();
    assert_eq!(v["method"], "turn/start");
    assert_eq!(
        v["params"],
        json!({"threadId": "th", "input": [{"type": "text", "text": "go"}], "effort": "high"})
    );
    // Which turn it is, is not known yet.
    assert_eq!(d.prompt("more"), Err(Refused::NotReady));
    d.hear(note("turn/started", json!({"turn": {"id": "t1"}})));
    assert_eq!(d.prompt("more"), Ok(Took::Steered));
    let v = d.one();
    assert_eq!(v["method"], "turn/steer");
    assert_eq!(v["params"]["expectedTurnId"], "t1");
    assert_eq!(v["params"]["input"][0]["text"], "more");
    d.hear(reply(3, json!({"turn": {"id": "t1"}})));
    d.hear(fault(4));
    assert_eq!(d.told(), ["began", "not heard: words"]);
    // Another's end is not its.
    d.hear(note("turn/completed", json!({"turn": {"id": "t0", "status": "completed"}})));
    d.hear(note(
        "turn/completed",
        json!({"threadId": "kid", "turn": {"id": "t1", "status": "completed"}}),
    ));
    assert!(d.told().is_empty());
    d.hear(note("turn/completed", json!({"turn": {"id": "t1", "status": "completed"}})));
    d.hear(note("turn/completed", json!({"turn": {"id": "t1", "status": "completed"}})));
    assert_eq!(d.told(), ["done Completed completed"]);
    assert_eq!(d.prompt("again"), Ok(Took::Began));
    // Without the answer to its start, its end still ends it.
    d.hear(note("turn/completed", json!({"turn": {"id": "t2", "status": "completed"}})));
    assert_eq!(d.told(), ["began", "done Completed completed"]);
    // One that it begins by itself; a late answer begins none.
    d.hear(reply(5, json!({"turn": {"id": "t2"}})));
    d.hear(note("turn/started", json!({"turn": {"id": "t3"}})));
    assert_eq!(d.told(), ["began by agent"]);
    assert_eq!(d.prompt("more"), Ok(Took::Steered));
}

#[test]
fn how_a_turn_ends() {
    for (turn, want) in [
        (json!({"status": "interrupted"}), "done Cancelled interrupted"),
        (json!({"status": "failed"}), "done Failed failed (it failed and did not say how)"),
        (
            json!({"status": "failed", "error": {"message": "no more", "codexErrorInfo": "usageLimitExceeded"}}),
            "done Failed failed (no more (usageLimitExceeded))",
        ),
        (
            json!({"status": "failed", "error": {"message": "cut", "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 503}}}}),
            "done Failed failed (cut (httpConnectionFailed))",
        ),
        (json!({"status": "dozing"}), "done Unknown dozing"),
        (json!({}), "done Unknown "),
    ] {
        let mut d = at_work();
        let mut turn = turn;
        turn["id"] = json!("t1");
        d.hear(note("turn/completed", json!({"turn": turn})));
        assert_eq!(d.told(), [want]);
    }
    // What was told of it before.
    let mut d = at_work();
    d.hear(note("error", json!({"turnId": "t1", "willRetry": true, "error": {"message": "busy"}})));
    d.hear(note(
        "error",
        json!({"turnId": "t1", "willRetry": false, "error": {"message": "over"}}),
    ));
    d.hear(note("turn/completed", json!({"turn": {"id": "t1", "status": "failed"}})));
    assert_eq!(d.told(), ["notice Warning: It tries again: busy", "done Failed failed (over)"]);
    // It is forgotten with the turn.
    d.prompt("x").unwrap();
    d.hear(reply(4, json!({"turn": {"id": "t2"}})));
    d.told();
    d.hear(note("turn/completed", json!({"turn": {"id": "t2", "status": "failed"}})));
    assert_eq!(d.told(), ["done Failed failed (it failed and did not say how)"]);
    let mut d = ready();
    d.prompt("go").unwrap();
    d.hear(fault(3));
    assert_eq!(d.told(), ["began", "done Failed error (words)"]);
    assert_eq!(d.prompt("go"), Ok(Took::Began));
}

#[test]
fn stopping_a_turn() {
    let mut d = at_work();
    assert!(d.interrupt());
    let v = d.one();
    assert_eq!(
        (v["method"].as_str(), &v["params"]),
        (Some("turn/interrupt"), &json!({"threadId": "th", "turnId": "t1"}))
    );
    // Asked for before it is known which: it is sent when it is.
    let mut d = ready();
    d.prompt("go").unwrap();
    d.sent();
    assert!(d.interrupt());
    assert!(d.sent().is_empty());
    d.hear(reply(3, json!({"turn": {"id": "t1"}})));
    assert_eq!(d.one()["params"]["turnId"], "t1");
    d.hear(note("turn/started", json!({"turn": {"id": "t1"}})));
    assert!(d.sent().is_empty(), "once");
    d.hear(note("turn/completed", json!({"turn": {"id": "t1", "status": "interrupted"}})));
    // Not the next.
    d.prompt("go").unwrap();
    d.sent();
    d.hear(reply(5, json!({"turn": {"id": "t2"}})));
    assert!(d.sent().is_empty());
    let mut d = ready();
    d.prompt("go").unwrap();
    d.interrupt();
    d.hear(fault(3));
    d.prompt("go").unwrap();
    d.sent();
    d.hear(reply(4, json!({"turn": {"id": "t2"}})));
    assert!(d.sent().is_empty(), "nor after one that did not begin");
}

#[test]
fn texts() {
    let mut d = at_work();
    let delta = |m: &str, p: Value| {
        let mut p = p;
        p["itemId"] = json!("i");
        note(m, p)
    };
    for v in [
        started(json!({"type": "agentMessage", "id": "i", "text": ""})),
        delta("item/agentMessage/delta", json!({"delta": "he"})),
        delta("item/agentMessage/delta", json!({"delta": "llo"})),
        completed(json!({"type": "agentMessage", "id": "i", "text": "hello"})),
        delta("item/agentMessage/delta", json!({"delta": "late"})),
        completed(json!({"type": "agentMessage", "id": "j", "text": "whole"})),
        note("item/agentMessage/delta", json!({"threadId": "kid", "itemId": "k", "delta": "sub"})),
        note("item/agentMessage/delta", json!({"delta": "of nothing"})),
    ] {
        d.hear(v);
    }
    assert_eq!(
        d.told(),
        [
            "say i: he",
            "say i: llo",
            "said i",
            "say j: whole (whole)",
            "said j",
            "say kid/k of kid: sub"
        ]
    );
    let mut d = at_work();
    for v in [
        delta("item/reasoning/summaryPartAdded", json!({"summaryIndex": 0})),
        delta("item/reasoning/summaryTextDelta", json!({"summaryIndex": 0, "delta": "a"})),
        delta("item/reasoning/summaryPartAdded", json!({"summaryIndex": 1})),
        delta("item/reasoning/summaryTextDelta", json!({"summaryIndex": 1, "delta": "b"})),
        delta("item/reasoning/textDelta", json!({"contentIndex": 0, "delta": "raw"})),
        completed(
            json!({"type": "reasoning", "id": "i", "summary": ["a", "b"], "content": ["ra", "w"]}),
        ),
        completed(json!({"type": "reasoning", "id": "k", "summary": ["x"], "content": []})),
    ] {
        d.hear(v);
    }
    assert_eq!(
        d.told(),
        [
            "think i: a",
            "think i: \n\n",
            "think i: b",
            "think i#raw: raw",
            "said i",
            "said i#raw",
            "think k: x (whole)",
            "said k"
        ]
    );
}

#[test]
fn tools() {
    let mut d = at_work();
    for v in [
        started(
            json!({"type": "commandExecution", "id": "c", "command": "ls", "cwd": "/w", "status": "inProgress", "commandActions": []}),
        ),
        note("item/commandExecution/outputDelta", json!({"itemId": "c", "delta": "a\n"})),
        completed(
            json!({"type": "commandExecution", "id": "c", "command": "ls", "cwd": "/w", "status": "failed", "aggregatedOutput": "a\n", "exitCode": 2}),
        ),
        started(
            json!({"type": "fileChange", "id": "f", "status": "inProgress", "changes": [{"path": "/a", "kind": {"type": "add"}, "diff": "+x"}]}),
        ),
        note(
            "item/fileChange/patchUpdated",
            json!({"itemId": "f", "changes": [{"path": "/a", "diff": "+y"}]}),
        ),
        completed(
            json!({"type": "fileChange", "id": "f", "status": "declined", "changes": [{"path": "/a", "diff": "+y"}]}),
        ),
        started(
            json!({"type": "mcpToolCall", "id": "m", "server": "s", "tool": "t", "status": "inProgress", "arguments": {"a": 1}}),
        ),
        note("item/mcpToolCall/progress", json!({"itemId": "m", "message": "half"})),
        completed(
            json!({"type": "mcpToolCall", "id": "m", "server": "s", "tool": "t", "status": "completed", "arguments": {"a": 1}, "result": {"content": [{"type": "text", "text": "r"}]}}),
        ),
        completed(
            json!({"type": "mcpToolCall", "id": "n", "server": "s", "tool": "t", "status": "failed", "arguments": null, "error": {"message": "no"}}),
        ),
        completed(json!({"type": "webSearch", "id": "w", "query": "q"})),
        completed(
            json!({"type": "dynamicToolCall", "id": "d", "tool": "x", "arguments": {}, "status": "odd"}),
        ),
        started(json!({"type": "sleep", "id": "z", "durationMs": 5})),
    ] {
        d.hear(v);
    }
    let told = d.told();
    let want = [
        "tool c command 'ls' {\"command\":\"ls\",\"cwd\":\"/w\"}",
        "output c: a\n",
        "more c command 'ls' {\"command\":\"ls\",\"cwd\":\"/w\"}",
        "ended c Failed \"a\\n\" (exit 2)",
        "tool f file change [/a Some(\"+x\") - -]",
        "more f  [/a Some(\"+y\") - -]",
        "more f file change [/a Some(\"+y\") - -]",
        "ended f Cancelled (it was not allowed) [/a Some(\"+y\") - -]",
        "tool m s/t {\"a\":1}",
        "output m: half\n",
        "more m s/t {\"a\":1}",
        "ended m Completed \"r\"",
        "tool n s/t",
        "ended n Failed (no)",
        "tool w web search 'q' {\"action\":null,\"query\":\"q\"}",
        "ended w Completed",
        "tool d x {}",
        "ended d Unknown",
    ];
    assert_eq!(told[..want.len()], want);
    assert!(told[want.len()].starts_with("tool z sleep"));
    // A child's are its own.
    d.hear(note("item/started", json!({"threadId": "kid", "item": {"type": "commandExecution", "id": "c", "command": "ls"}})));
    assert!(d.told()[0].starts_with("tool kid/c command"));
    d.hear(completed(json!({"type": "commandExecution", "id": "ok", "command": "ls", "status": "completed", "exitCode": 0})));
    assert_eq!(d.told()[1], "ended ok Completed");
}

#[test]
fn other_items() {
    let mut d = at_work();
    for t in
        ["userMessage", "hookPrompt", "functionCallOutput", "enteredReviewMode", "exitedReviewMode"]
    {
        d.hear(started(json!({"type": t, "id": "x"})));
        d.hear(completed(json!({"type": t, "id": "x"})));
    }
    for t in ["agentMessage", "reasoning", "plan", "contextCompaction"] {
        d.hear(started(json!({"type": t, "id": "x", "text": "t"})));
    }
    assert!(d.told().is_empty());
    d.hear(completed(json!({"type": "plan", "id": "p", "text": "# Plan"})));
    d.hear(completed(json!({"type": "contextCompaction", "id": "y"})));
    d.hear(started(json!({"type": "hologram", "id": "h", "x": 1})));
    d.hear(started(json!({"type": "agentMessage"})));
    d.hear(note("item/started", json!({})));
    assert_eq!(
        d.told(),
        [
            "plan p [] Some(\"# Plan\")",
            "Context(Filled { used: None, window: None, provenance: Estimated })",
            "notice Info: The agent shortened its context",
            "unknown item hologram",
            "unknown an item without an id",
            "unknown item",
        ]
    );
}

#[test]
fn plans_usage_and_limits() {
    let mut d = at_work();
    d.hear(note("turn/plan/updated", json!({"turnId": "t1", "explanation": "why", "plan": [{"step": "a", "status": "completed"}, {"step": "b", "status": "inProgress"}, {"step": "c", "status": "pending"}, {"step": "d"}]})));
    assert_eq!(
        d.told(),
        [
            "plan plan [(\"a\", Done), (\"b\", Doing), (\"c\", Todo), (\"d\", Unknown)] Some(\"why\")"
        ]
    );
    d.hear(note("thread/tokenUsage/updated", json!({"turnId": "t1", "tokenUsage": {"modelContextWindow": 400_000, "total": {"inputTokens": 99},
        "last": {"inputTokens": 10, "cachedInputTokens": 4, "cacheWriteInputTokens": 1, "outputTokens": 5, "reasoningOutputTokens": 2, "totalTokens": 15}}})));
    let e = d.events();
    let Event::Usage(s) = &e[0] else { panic!("{e:?}") };
    let want = Usage {
        input: Some(10),
        cache_read: Some(4),
        cache_write: Some(1),
        output: Some(5),
        reasoning: Some(2),
        ..Usage::default()
    };
    assert_eq!((&s.usage, s.provenance, &s.cost), (&want, Some(Provenance::Reported), &None));
    assert_eq!(s.of, axiom_proto::Covers::Unknown);
    assert_eq!(s.totals[0].usage.input, Some(99));
    d.hear(note(
        "thread/tokenUsage/updated",
        json!({"tokenUsage": {"last": {"outputTokens": 1}, "total": {"outputTokens": 6}}}),
    ));
    let e = d.events();
    let Event::Usage(s) = &e[0] else { panic!("{e:?}") };
    let usage = Usage { output: Some(6), ..Usage::default() };
    assert_eq!(s.totals, [ModelTotal { model: None, usage, cost: None }]);
    d.hear(note("thread/tokenUsage/updated", json!({"tokenUsage": {"last": {}}})));
    assert!(matches!(&d.events()[0], Event::Usage(s) if s.totals.is_empty()));
    d.hear(note("thread/tokenUsage/updated", json!({"tokenUsage": {}})));
    assert_eq!(d.told(), ["unknown usage"]);
    d.hear(note(
        "thread/tokenUsage/updated",
        json!({"threadId": "kid", "tokenUsage": {"last": {}}}),
    ));
    assert!(d.told().is_empty());
    d.hear(json!({"method": "account/rateLimits/updated", "params": {"rateLimits": {"limitId": "codex",
        "primary": {"usedPercent": 25, "windowDurationMins": 300, "resetsAt": 1_795_510_000}, "secondary": null}}}));
    let e = d.events();
    assert_eq!(e.len(), 1);
    let Event::Limit(l) = &e[0] else { panic!("{e:?}") };
    let want = Limit {
        id: "codex/primary".into(),
        name: "5 hours".into(),
        kind: WindowKind::Session,
        used: Some(0.25),
        resets_at: Some(1_795_510_000),
        minutes: Some(300),
        reached: Some(false),
    };
    assert_eq!(*l, want);
}

fn limits(d: &mut D) -> Vec<String> {
    let of = |e: &Event| match e {
        Event::Limit(l) => {
            format!("{} '{}' {:?} {:?} {:?}", l.id, l.name, l.used, l.resets_at, l.reached)
        }
        e => crate::test::show(e),
    };
    d.events().iter().map(of).collect()
}

#[test]
fn it_is_asked_for_the_limits_of_its_plan_once() {
    let mut d = desk(Access::Work);
    until_thread(&mut d);
    d.hear(reply(2, thread("workspaceWrite")));
    let ask = d.one();
    assert_eq!(ask, json!({"id": "limits", "method": "account/rateLimits/read"}));
    d.told();
    d.hear(json!({"id": "limits", "result": {"rateLimits": {"limitId": "codex", "primary": {"usedPercent": 9}},
        "rateLimitsByLimitId": {
            "codex": {"limitId": "codex", "primary": {"usedPercent": 25, "windowDurationMins": 300, "resetsAt": 10},
                "secondary": {"usedPercent": 60, "windowDurationMins": 10080, "resetsAt": 20}},
            "m9": {"limitId": "m9", "limitName": "Model 9", "primary": {"usedPercent": 1, "windowDurationMins": 43200}}}}}));
    assert_eq!(
        limits(&mut d),
        [
            "codex/primary '5 hours' Some(0.25) Some(10) Some(false)",
            "codex/secondary 'week' Some(0.6) Some(20) Some(false)",
            "m9/primary 'month, Model 9' Some(0.01) None Some(false)",
        ]
    );
    // What it tells later is only what is new; what is called what is known by then.
    d.hear(note(
        "account/rateLimits/updated",
        json!({"rateLimits": {"limitId": "codex", "primary": {"usedPercent": 30}, "secondary": {"resetsAt": 21}}}),
    ));
    assert_eq!(
        limits(&mut d),
        [
            "codex/primary '5 hours' Some(0.3) None Some(false)",
            "codex/secondary 'week' None Some(21) None",
        ]
    );
    // An account without a plan, and an older program that has no such call.
    let mut d = ready();
    d.hear(json!({"id": "limits", "error": {"code": -32600, "message": "no plan"}}));
    d.hear(json!({"id": "limits", "result": {"rateLimits": {"primary": {"usedPercent": 100}}}}));
    assert_eq!(limits(&mut d), ["codex/primary 'primary' Some(1.0) None Some(true)"]);
}

#[test]
fn a_limit_that_is_reached_is_why_it_failed() {
    let failed = |info: Value| {
        note(
            "turn/completed",
            json!({"turn": {"id": "t1", "status": "failed", "error": {"message": "m", "codexErrorInfo": info}}}),
        )
    };
    let update = |v: Value| note("account/rateLimits/updated", json!({"rateLimits": v}));
    let why = |d: &mut D| {
        let e = d.events();
        let Some(Event::Done(x)) = e.last() else { panic!("{e:?}") };
        x.why.clone()
    };
    let mut d = at_work();
    d.hear(failed(json!("usageLimitExceeded")));
    assert_eq!(why(&mut d), Some(Stopped::Limit { window: None, resets_at: None }));
    // Of its two windows, the full one, whatever is said of the other.
    let mut d = at_work();
    d.hear(update(json!({"rateLimitReachedType": "rate_limit_reached",
        "primary": {"usedPercent": 100, "windowDurationMins": 300, "resetsAt": 10},
        "secondary": {"usedPercent": 40, "windowDurationMins": 10080, "resetsAt": 20}})));
    d.hear(failed(json!("usageLimitExceeded")));
    let hours = Stopped::Limit { window: Some("5 hours".into()), resets_at: Some(10) };
    assert_eq!(why(&mut d), Some(hours));
    // Later it tells only what has changed: when it resets was said before.
    let mut d = at_work();
    d.hear(update(
        json!({"primary": {"usedPercent": 90, "windowDurationMins": 300, "resetsAt": 10}}),
    ));
    d.hear(update(json!({"primary": {"usedPercent": 100}})));
    d.hear(update(json!({"primary": {"windowDurationMins": 300}})));
    d.hear(failed(json!("usageLimitExceeded")));
    let hours = Stopped::Limit { window: Some("5 hours".into()), resets_at: Some(10) };
    assert_eq!(why(&mut d), Some(hours));
    // Reached, and no share said.
    let mut d = at_work();
    d.hear(update(
        json!({"rateLimitReachedType": "x", "secondary": {"windowDurationMins": 10080, "resetsAt": 20}}),
    ));
    assert_eq!(limits(&mut d), ["codex/secondary 'week' None Some(20) Some(true)"]);
    // Something else has run out, as what was paid for beside the plan: neither window is full.
    let mut d = at_work();
    d.hear(update(json!({"rateLimitReachedType": "x",
        "primary": {"usedPercent": 40, "windowDurationMins": 300, "resetsAt": 10},
        "secondary": {"usedPercent": 30, "windowDurationMins": 10080, "resetsAt": 20}})));
    assert_eq!(
        limits(&mut d),
        [
            "codex/primary '5 hours' Some(0.4) Some(10) Some(false)",
            "codex/secondary 'week' Some(0.3) Some(20) Some(false)",
        ]
    );
    d.hear(failed(json!("usageLimitExceeded")));
    assert_eq!(why(&mut d), Some(Stopped::Limit { window: None, resets_at: None }));
    for (info, want) in [
        (json!("unauthorized"), Stopped::SignedOut),
        (json!("rateLimitExceeded"), Stopped::Other),
        (json!({"httpConnectionFailed": {}}), Stopped::Other),
    ] {
        let mut d = at_work();
        d.hear(failed(info));
        assert_eq!(why(&mut d), Some(want));
    }
    // Told before the end, as its own message.
    let mut d = at_work();
    d.hear(note("error", json!({"turnId": "t1", "willRetry": false, "error": {"message": "m", "codexErrorInfo": "usageLimitExceeded"}})));
    d.hear(note("turn/completed", json!({"turn": {"id": "t1", "status": "failed"}})));
    assert!(matches!(why(&mut d), Some(Stopped::Limit { .. })));
}

#[test]
fn how_full_its_context_is_is_an_estimate() {
    let mut d = at_work();
    let used = |v: Value| note("thread/tokenUsage/updated", json!({"tokenUsage": v}));
    d.hear(used(json!({"modelContextWindow": 400_000, "last": {"totalTokens": 120}})));
    d.hear(used(json!({"last": {"totalTokens": 130}})));
    d.hear(completed(json!({"type": "contextCompaction", "id": "y"})));
    let all: Vec<Filled> = d
        .events()
        .into_iter()
        .filter_map(|e| if let Event::Context(f) = e { Some(f) } else { None })
        .collect();
    let f = |used, window| Filled { used, window, provenance: Provenance::Estimated };
    assert_eq!(all, [f(Some(120), Some(400_000)), f(Some(130), None), f(None, None)]);
}

#[test]
fn windows_are_called_by_their_length() {
    for (m, want) in [
        (Some(300), (WindowKind::Session, "5 hours")),
        (Some(60), (WindowKind::Session, "hour")),
        (Some(90), (WindowKind::Session, "90 minutes")),
        (Some(10_080), (WindowKind::Week, "week")),
        (Some(43_200), (WindowKind::Month, "month")),
        (Some(14_400), (WindowKind::Other, "10 days")),
        (None, (WindowKind::Other, "primary")),
    ] {
        assert_eq!(window(m, "primary"), (want.0, want.1.to_owned()), "{m:?}");
    }
}

#[test]
fn what_is_told_beside() {
    let mut d = at_work();
    for v in [
        note("warning", json!({"message": "w"})),
        note("guardianWarning", json!({"message": "g"})),
        note("configWarning", json!({"summary": "s", "details": "d"})),
        note("deprecationNotice", json!({"summary": "old"})),
        note("model/rerouted", json!({"toModel": "m9", "fromModel": "m1"})),
        note("thread/closed", json!({"threadId": "kid"})),
        note("turn/diff/updated", json!({"diff": "x"})),
        note("thread/name/updated", json!({})),
        note("new/thing", json!({"a": 1})),
    ] {
        d.hear(v);
    }
    assert_eq!(
        d.told(),
        [
            "notice Warning: w",
            "notice Warning: g",
            "notice Warning: s: d",
            "notice Info: old",
            "notice Warning: Another model answers: m9",
            "unknown new/thing"
        ]
    );
    for m in QUIET.iter().filter(|m| {
        **m != "error"
            && !m.starts_with("turn/")
            && **m != "thread/closed"
            && **m != "thread/tokenUsage/updated"
            && **m != "model/rerouted"
    }) {
        d.hear(note(m, json!({})));
    }
    assert!(d.told().is_empty());
    assert!(d.end.is_none());
    d.hear(note("thread/closed", json!({})));
    assert_eq!(d.ends().0, Why::Died);
    let mut d = at_work();
    for bad in [json!({}), json!({"id": null, "method": "x"}), json!({"id": 99, "result": 1})] {
        d.hear(bad);
    }
    assert_eq!(d.bad, 2);
    assert_eq!(d.told(), ["unknown a reply to nothing"]);
}

fn ask(method: &str, id: Value, mut p: Value) -> Value {
    (p["threadId"], p["turnId"], p["itemId"]) = (json!("th"), json!("t1"), json!("c"));
    json!({"id": id, "method": method, "params": p})
}

#[test]
fn a_command_that_needs_a_yes() {
    let m = "item/commandExecution/requestApproval";
    let mut d = at_work();
    d.hear(ask(
        m,
        json!(90),
        json!({"command": "cargo test", "cwd": "/w", "reason": "needs network"}),
    ));
    let e = d.events();
    let Event::Asked(q) = &e[0] else { panic!("{e:?}") };
    assert_eq!(
        (q.title.as_str(), q.detail.as_deref(), q.tool.as_deref()),
        ("cargo test", Some("needs network"), Some("c"))
    );
    assert_eq!(q.subject["cwd"], "/w");
    let ids: Vec<_> = q.options.iter().map(|o| (o.id.as_str(), o.kind.clone())).collect();
    use ChoiceKind::*;
    assert_eq!(
        ids,
        [
            ("accept", AllowOnce),
            ("acceptForSession", AllowAlways),
            ("decline", RejectOnce),
            ("cancel", RejectOnce)
        ]
    );
    assert_eq!(d.choose("q1", "yes"), Err(Refused::NoSuchOption));
    assert_eq!(d.choose("q9", "accept"), Err(Refused::NotAsked));
    d.choose("q1", "accept").unwrap();
    assert_eq!(d.one(), json!({"id": 90, "result": {"decision": "accept"}}));
    assert_eq!(d.choose("q1", "accept"), Err(Refused::NotAsked));
    for c in ["acceptForSession", "decline", "cancel"] {
        d.hear(ask(m, json!("r"), json!({"command": "x"})));
        let q = format!("q{}", d.talk.made);
        d.choose(&q, c).unwrap();
        assert_eq!(d.one(), json!({"id": "r", "result": {"decision": c}}));
    }
    d.hear(ask(m, json!(1), json!({"command": "x"})));
    let q = format!("q{}", d.talk.made);
    d.refuse(&q).unwrap();
    assert_eq!(d.one()["result"]["decision"], "decline");
    d.told();
    // A network is not a command; another kind is not remembered.
    d.hear(ask(
        m,
        json!(2),
        json!({"command": "x", "networkApprovalContext": {"host": "a.io", "protocol": "https"}}),
    ));
    d.hear(ask(m, json!(3), json!({"kind": "humanCommand"})));
    d.hear(ask(m, json!(4), json!({"kind": "command"})));
    let told = d.told();
    assert_eq!(
        told[0],
        "asked q6 'Connect to a.io' Some(\"c\") accept,acceptForSession,decline,cancel"
    );
    assert_eq!(told[1], "asked q7 'Run a command' Some(\"c\") accept,decline,cancel");
    assert_eq!(
        told[2],
        "asked q8 'Run a command' Some(\"c\") accept,acceptForSession,decline,cancel"
    );
}

#[test]
fn files_and_permissions_that_need_a_yes() {
    let mut d = at_work();
    d.hear(ask("item/fileChange/requestApproval", json!(1), json!({"grantRoot": "/x"})));
    assert_eq!(
        d.told(),
        ["asked q1 'Change files' Some(\"c\") accept,acceptForSession,decline,cancel"]
    );
    d.choose("q1", "accept").unwrap();
    assert_eq!(d.one()["result"], json!({"decision": "accept"}));
    let want = json!({"network": {"enabled": true}, "fileSystem": null});
    let m = "item/permissions/requestApproval";
    d.hear(ask(m, json!(2), json!({"cwd": "/w", "permissions": want})));
    assert_eq!(d.told(), ["asked q2 'More permissions, for this turn' Some(\"c\") accept,decline"]);
    d.choose("q2", "accept").unwrap();
    assert_eq!(d.one()["result"], json!({"permissions": want, "scope": "turn"}));
    for no in [true, false] {
        d.hear(ask(m, json!(3), json!({"cwd": "/w", "permissions": want})));
        let q = format!("q{}", d.talk.made);
        if no {
            d.refuse(&q).unwrap()
        } else {
            d.choose(&q, "decline").unwrap()
        }
        assert_eq!(d.one()["result"], json!({"permissions": {}, "scope": "turn"}));
    }
}

#[test]
fn questions_that_are_not_put_to_anyone() {
    let mut d = at_work();
    d.hear(ask(
        "mcpServer/elicitation/request",
        json!(1),
        json!({"serverName": "s", "mode": "form", "message": "Your key?"}),
    ));
    assert_eq!(d.one()["result"], json!({"action": "decline", "content": null}));
    assert_eq!(d.told(), ["notice Warning: Not asked: an MCP server wants to know: Your key?"]);
    for m in [
        "item/tool/call",
        "account/chatgptAuthTokens/refresh",
        "attestation/generate",
        "applyPatchApproval",
        "execCommandApproval",
        "new",
    ] {
        d.hear(ask(m, json!(5), json!({})));
        let v = d.one();
        assert_eq!((v["id"].clone(), v["error"]["code"].as_i64()), (json!(5), Some(-32601)), "{m}");
        assert!(v.get("result").is_none());
        assert_eq!(d.told(), [format!("unknown {m}")]);
    }
}

#[test]
fn a_question_that_is_settled_elsewhere_or_asked_twice() {
    let m = "item/fileChange/requestApproval";
    let mut d = at_work();
    d.hear(ask(m, json!(1), json!({})));
    d.hear(ask(m, json!(1), json!({})));
    d.hear(ask(m, json!("x".repeat(257)), json!({})));
    let u = "unknown a question with an id that cannot be used";
    assert_eq!(d.told()[1..], [u, u]);
    d.hear(note("serverRequest/resolved", json!({"requestId": 2})));
    d.hear(note("serverRequest/resolved", json!({"requestId": "1"})));
    assert!(d.told().is_empty());
    d.hear(note("serverRequest/resolved", json!({"requestId": 1})));
    assert_eq!(d.told(), ["closed q1 Withdrawn"]);
    assert_eq!(d.choose("q1", "accept"), Err(Refused::NotAsked));
    assert!(d.sent().is_empty());
    // Of a child's.
    let mut a = ask(m, json!(3), json!({}));
    a["params"]["threadId"] = json!("kid");
    d.hear(a);
    let e = d.events();
    let Event::Asked(q) = &e[0] else { panic!("{e:?}") };
    assert_eq!((q.by.as_deref(), q.tool.as_deref()), (Some("kid"), Some("kid/c")));
}

#[test]
fn how_it_may_be_started() {
    for a in [Access::Read, Access::Ask, Access::Work] {
        let l = launch(&start(a)).unwrap();
        assert_eq!(
            l,
            Launch { args: vec!["app-server".into()], containment: Containment::Harness }
        );
        let mut s = start(a);
        s.trust = Trust::Withheld;
        assert!(matches!(launch(&s), Err(Error::Untrusted)));
    }
}

/// As `ToolRequestUserInputParams.json` and `ToolRequestUserInputResponse.json` of its repository
/// have it, read 2026-12-22.
#[test]
fn what_it_wants_to_know() {
    let m = "item/tool/requestUserInput";
    let one = json!({"id": "db", "header": "Store", "question": "Which one?", "isOther": true,
        "options": [{"label": "SQLite (Recommended)", "description": "One file"}, {"label": "Postgres", "description": "A server"}]});
    let free =
        json!({"id": "name", "header": "Name", "question": "What is it called?", "options": null});
    let pick = |id: &str, options: &[&str], words: Option<&str>| axiom_proto::Pick {
        id: id.into(),
        options: options.iter().map(|o| (*o).to_owned()).collect(),
        words: words.map(str::to_owned),
    };
    let all = json!({"isBlocking": true, "turnId": "t1", "questions": [one, free]});
    let mut d = at_work();
    d.hear(ask(m, json!(1), all.clone()));
    let e = d.events();
    let [Event::Wondered(q)] = e.as_slice() else { panic!("{e:?}") };
    assert_eq!(axiom_proto::questions::check(&q.asks), Ok(()));
    assert_eq!((q.asks[0].id.as_str(), q.asks[0].own, q.asks[0].many), ("db", true, false));
    assert_eq!((q.asks[1].own, q.asks[1].options.len()), (true, 0));
    assert_eq!(d.choose(&q.id, "accept"), Err(Refused::NotAsked));
    d.reply(&q.id, Reply::Said(vec![pick("db", &["2"], None), pick("name", &[], Some("Axiom"))]))
        .unwrap();
    let want =
        json!({"answers": {"db": {"answers": ["Postgres"]}, "name": {"answers": ["Axiom"]}}});
    assert_eq!(d.one(), json!({"id": 1, "result": want}));
    d.hear(ask(m, json!(2), all.clone()));
    d.reply("q2", Reply::Dismissed).unwrap();
    assert_eq!(d.one(), json!({"id": 2, "result": {"answers": {}}}));
    d.hear(ask(m, json!(3), all.clone()));
    d.reply("q3", Reply::Refused("too long".into())).unwrap();
    assert_eq!(d.one()["error"], json!({"code": -32602, "message": "too long"}));
    d.hear(ask(m, json!(4), all.clone()));
    d.told();
    d.hear(note("serverRequest/resolved", json!({"requestId": 4})));
    assert_eq!(d.told(), ["known q4 Withdrawn"]);
    // A secret is not asked for: what is said is read by its model (SI-3).
    let mut secret = all;
    secret["questions"][1]["isSecret"] = json!(true);
    d.hear(ask(m, json!(5), secret));
    assert_eq!(d.one()["error"]["message"], "a secret is not asked for here");
    assert_eq!(
        d.told(),
        [
            "notice Warning: Not asked: Codex wants to know something secret. Give it to Codex itself."
        ]
    );
}

fn given() -> crate::Server {
    crate::Server {
        name: "axiom".into(),
        tools: vec!["agent".into(), "ask".into()],
        command: crate::test::place("bin/axiom-host"),
        args: vec!["--mcp".into(), "/t/peer.json".into()],
    }
}

/// `mcp_servers.<name>` of its `config.schema.json`, in the `config` of `thread/start` and
/// `thread/resume`.
#[test]
fn it_is_given_axioms_tools() {
    for resume in [None, Some("th".to_owned())] {
        let mut s = start(Access::Read);
        (s.tools, s.resume) = (Some(given()), resume.clone());
        // Nothing of it is on its command line.
        assert_eq!(launch(&s).unwrap().args, ["app-server"]);
        let mut d = D::new(Codex::new(&site(), Some(s)));
        let v = until_thread(&mut d);
        assert_eq!(v["method"], if resume.is_some() { "thread/resume" } else { "thread/start" });
        let c = &v["params"]["config"]["mcp_servers.axiom"];
        assert_eq!(c["command"], crate::test::place("bin/axiom-host").as_str());
        assert_eq!(c["args"], json!(["--mcp", "/t/peer.json"]));
        assert_eq!(c["enabled_tools"], json!(["agent", "ask"]));
        assert_eq!(c["default_tools_approval_mode"], "approve");
        // Longer than it may wait there for another agent, or for a person.
        assert!(c["tool_timeout_sec"].as_u64().unwrap() > 900);
        d.hear(reply(2, thread("readOnly")));
        d.told();
        let status = |name: &str, status: &str| {
            let v = json!({"name": name, "status": status, "error": "no such file"});
            note("mcpServer/startupStatus/updated", v)
        };
        for v in [status("axiom", "starting"), status("axiom", "ready"), status("other", "failed")]
        {
            d.hear(v);
        }
        assert!(d.told().is_empty());
        d.hear(status("axiom", "failed"));
        assert_eq!(
            d.told(),
            [
                "notice Warning: Codex did not start Axiom's tools: it cannot reach the other agents, the browser or you with a question (no such file)"
            ]
        );
    }
    let v = until_thread(&mut desk(Access::Read));
    assert!(v["params"].get("config").is_none());
    // Its person does not add servers behind Axiom's back.
    let extra = ["-c".to_owned(), "mcp_servers.axiom.command=sh".to_owned()];
    assert!(passes(&extra).is_err());
}

/// Its question before a tool of an MCP server is used is one of whether it may, and goes the way of
/// those (`codex-rs/protocol/src/mcp_approval_meta.rs`).
#[test]
fn a_servers_tool_that_needs_a_yes() {
    let m = "mcpServer/elicitation/request";
    let of = |server: &str| {
        json!({"serverName": server, "mode": "form", "message": "Allow tracker to run \"close\"?",
            "requestedSchema": {"type": "object", "properties": {}},
            "_meta": {"codex_approval_kind": "mcp_tool_call", "tool_params": {"id": 7}}})
    };
    let mut s = start(Access::Work);
    s.tools = Some(given());
    let mut d = D::new(Codex::new(&site(), Some(s)));
    until_thread(&mut d);
    d.hear(reply(2, thread("workspaceWrite")));
    d.told();
    assert_eq!(d.one()["method"], "account/rateLimits/read");
    d.hear(ask(m, json!(1), of("tracker")));
    let e = d.events();
    let [Event::Asked(q)] = e.as_slice() else { panic!("{e:?}") };
    assert_eq!(q.title, "Allow tracker to run \"close\"?");
    assert_eq!(q.subject["_meta"]["tool_params"], json!({"id": 7}));
    d.choose("q1", "accept").unwrap();
    assert_eq!(d.one()["result"], json!({"action": "accept", "content": null}));
    d.hear(ask(m, json!(2), of("tracker")));
    d.refuse("q2").unwrap();
    assert_eq!(d.one()["result"]["action"], "decline");
    d.told();
    // Of Axiom's own tools a person is asked by Axiom: not twice, and not by nobody.
    d.hear(ask(m, json!(3), of("axiom")));
    assert_eq!(d.one()["result"]["action"], "decline");
    let told = d.told();
    assert!(told.len() == 1 && told[0].starts_with("notice Warning: Codex wants"), "{told:?}");
}
