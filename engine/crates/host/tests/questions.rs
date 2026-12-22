//! What agents want to know from their person, through the real host: with Axiom's tool `ask` over its
//! MCP server, and by a program's own protocol. Every program plays a script.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use axiom_proto::{questions::Closed, *};
use serde_json::{Value, json};

use crate::{
    common::refused,
    peers::{
        A, FAKE, T, acp, done, hear, last_state, prompted, sleep, stopped, tell, turn, uses, wait,
        words,
    },
};

/// Axiom's `ask` tool, through the server it was given.
fn asks(questions: Value) -> Value {
    json!({"mcp": {"name": "ask", "arguments": {"questions": questions}}})
}
fn store() -> Value {
    asks(json!([
        {"head": "Store", "text": "Where should it be kept?", "options": [
            {"label": "SQLite", "detail": "One file"}, {"label": "Postgres", "detail": "A server"}]},
        {"text": "Which of these too?", "many": true, "own": false, "options": [
            {"label": "Tests"}, {"label": "Docs"}, {"label": "Neither"}]}
    ]))
}
fn pick(id: &str, options: &[&str], words: Option<&str>) -> Pick {
    let options = options.iter().map(|o| (*o).to_owned()).collect();
    Pick { id: id.into(), options, words: words.map(str::to_owned) }
}
fn both() -> Vec<Pick> {
    vec![pick("1", &["2"], None), pick("2", &["1", "2"], None)]
}

struct Q {
    id: QuestionId,
    agent: AgentId,
    asks: Vec<Ask>,
    digest: String,
}

impl T {
    async fn wondered(&mut self) -> Q {
        self.until(|b| match b {
            Body::QuestionOpened { question, agent, asks, digest, .. } => Some(Q {
                id: question.clone(),
                agent: agent.clone(),
                asks: asks.clone(),
                digest: digest.clone(),
            }),
            _ => None,
        })
        .await
    }
    fn says(&self, q: &Q, digest: &str, answers: Vec<Pick>) -> Call {
        let (session, question) = (self.s.clone(), q.id.clone());
        Call::QuestionAnswer { session, question, digest: digest.into(), answers }
    }
    async fn says_to(&mut self, q: &Q, answers: Vec<Pick>) {
        let call = self.says(q, &q.digest, answers);
        self.c.call(call).await.unwrap();
    }
    fn closed(&self, q: &Q) -> Vec<(Closed, Vec<Pick>)> {
        let of = |b: &Body| match b {
            Body::QuestionClosed { question, how, said } if *question == q.id => {
                Some((*how, said.clone()))
            }
            _ => None,
        };
        self.log.iter().filter_map(of).collect()
    }
    async fn until_closed(&mut self, q: &Q) -> Closed {
        let since = std::time::Instant::now();
        while self.closed(q).is_empty() {
            assert!(since.elapsed() < Duration::from_secs(20), "it stays open");
            self.hear_for(Duration::from_millis(50)).await;
        }
        self.closed(q)[0].0
    }
    async fn waiting(&mut self) -> Vec<Waits> {
        serde_json::from_value(self.c.call(Call::Waiting {}).await.unwrap()).unwrap()
    }
    fn questions(&self) -> usize {
        self.log.iter().filter(|b| matches!(b, Body::QuestionOpened { .. })).count()
    }
}

/// SI-2: a question is no approval. It has its own events and its own answer, only what was shown can
/// be answered, and nothing of it is on the record of what was allowed.
#[tokio::test]
async fn one_asks_its_person_and_goes_on_with_the_answer() {
    let mut t = T::new().await;
    let lead = t.agent("Lead", &acp(&[hear("go"), store(), words("Then Postgres."), done()])).await;
    let run = t.prompt(&lead, "go").await;
    let q = t.wondered().await;
    assert_eq!((q.asks.len(), &q.agent), (2, &lead.id));
    assert_eq!((q.asks[0].head.as_str(), q.asks[0].own, q.asks[0].many), ("Store", true, false));
    assert_eq!((q.asks[1].own, q.asks[1].many), (false, true));
    t.hear_for(Duration::from_millis(100)).await;
    assert_eq!(last_state(&t.log, &lead), Some(AgentState::Asking));
    let all = t.waiting().await;
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!((all[0].need, all[0].question.as_ref()), (Need::Question, Some(&q.id)));
    assert_eq!((all[0].request.as_ref(), all[0].name.as_str()), (None, "Lead"));
    assert_eq!(all[0].subject, "Where should it be kept?");
    // An answer to anything but what was shown, or to less of it, is none; a yes is none either.
    let bad = t.says(&q, "another", both());
    assert_eq!(refused(t.c.call(bad).await).code, ErrorCode::BadRequest);
    let half = t.says(&q, &q.digest, vec![pick("1", &["2"], None)]);
    assert_eq!(refused(t.c.call(half).await).message, "not everything is answered");
    let own = vec![pick("1", &["1"], None), pick("2", &[], Some("Both"))];
    let own = t.says(&q, &q.digest, own);
    assert_eq!(refused(t.c.call(own).await).message, "it is not to be answered in own words");
    let yes = Call::Answer {
        session: t.s.clone(),
        request: RequestId(q.id.0.clone()),
        answer: Answer::Once,
        digest: q.digest.clone(),
        words: None,
    };
    assert_eq!(refused(t.c.call(yes).await).code, ErrorCode::NotFound);
    assert!(t.closed(&q).is_empty());
    t.says_to(&q, both()).await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!(
        lead.last(),
        "They answered.\nWhere should it be kept?\n- Postgres\nWhich of these too?\n- Tests\n- Docs\n\
         (This answers what you asked, and allows nothing.)\n"
    );
    assert_eq!(t.closed(&q), [(Closed::Answered, both())]);
    let states: Vec<AgentState> = t
        .log
        .iter()
        .filter_map(|b| match b {
            Body::AgentState { agent, state } if *agent == lead.id => Some(*state),
            _ => None,
        })
        .collect();
    use AgentState::*;
    // Before its program is started a person is asked too.
    assert_eq!(states, [Waiting, Running, Asking, Running, Asking, Running, Done]);
    let log = T::audit_of(
        t.c.call(Call::Audit { after: 0, limit: 10, session: None, before: None }).await.unwrap(),
    );
    assert_eq!(log.len(), 1, "only its program's start: {log:?}");
    let again = t.says(&q, &q.digest, both());
    assert_eq!(refused(t.c.call(again).await).code, ErrorCode::NotFound);
}

/// Put away, it hears so in words; what cannot be shown whole is not asked, and it hears why.
#[tokio::test]
async fn what_is_put_away_and_what_is_not_asked() {
    let mut t = T::new().await;
    let long = "x".repeat(5000);
    let lead = t
        .agent(
            "Lead",
            &acp(&turn(&[
                store(),
                asks(json!([{"text": long}])),
                asks(json!([])),
                asks(json!([{"text": "a"}, {"text": "b"}, {"text": "c"}, {"text": "d"}, {"text": "e"}])),
                asks(json!([{"text": "a", "own": false}])),
            ])),
        )
        .await;
    let run = t.prompt(&lead, "go").await;
    let q = t.wondered().await;
    let call = Call::QuestionDismiss { session: t.s.clone(), question: q.id.clone() };
    t.c.call(call.clone()).await.unwrap();
    assert_eq!(refused(t.c.call(call).await).code, ErrorCode::NotFound);
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!(t.closed(&q), [(Closed::Dismissed, vec![])]);
    let used = lead.used();
    let words = "The person did not answer; go on with your best judgement, or stop.";
    assert_eq!(used[0], (words.to_owned(), true));
    let not = [
        "Not asked: its text has 5000 bytes; more than 4096 cannot be shown whole.",
        "Not asked: nothing is asked.",
        "Not asked: 5 things are asked at once; 4 may be.",
        "Not asked: the question 1 has neither options nor room for own words.",
    ];
    for (u, why) in used[1..].iter().zip(not) {
        assert_eq!(*u, (why.to_owned(), false));
    }
    assert_eq!(t.questions(), 1);
}

/// What its person says meanwhile is said, and the question stays.
#[tokio::test]
async fn what_is_said_meanwhile_does_not_answer_it() {
    let mut t = T::new().await;
    // One that hears what is said while it works.
    let a = t.codex(&[store(), json!({"hear": {"method": "turn/steer"}, "as": "q"})]).await;
    let run = t.prompt(&a, "go").await;
    let q = t.wondered().await;
    assert_eq!(t.prompt(&a, "Take your time.").await, run);
    t.hear_for(Duration::from_millis(400)).await;
    assert!(t.closed(&q).is_empty());
    t.says_to(&q, both()).await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert!(a.last().contains("- Postgres"), "{}", a.last());
    assert_eq!(a.told("Take your time."), 1);
}

impl T {
    /// Agents wait for their person for that long, in the hosts that follow.
    async fn patience(&mut self, ms: u64) {
        std::fs::write(self.f.dir.path().join("patience"), ms.to_string()).unwrap();
        self.restart().await;
    }
}

/// A question outlives the call that asked it, and its turn. The answer reaches the agent as its
/// person's words, once.
#[tokio::test]
async fn an_answer_that_comes_late_is_a_message() {
    let mut t = T::new().await;
    t.patience(300).await;
    let lead = t
        .agent(
            "Lead",
            &acp(&[hear("go"), store(), words("Later, then."), done(), prompted(), done()]),
        )
        .await;
    let run = t.prompt(&lead, "go").await;
    let q = t.wondered().await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert!(lead.used()[0].1 && lead.last().contains("have not answered yet"), "{}", lead.last());
    assert_eq!(last_state(&t.log, &lead), Some(AgentState::Done));
    assert!(t.closed(&q).is_empty());
    assert!(t.waiting().await.iter().any(|w| w.question.as_ref() == Some(&q.id)));
    t.says_to(&q, vec![pick("1", &[], Some("On paper")), pick("2", &["3"], None)]).await;
    assert_eq!(t.next_end(&lead).await, Outcome::Completed);
    let answer = "My answer to what you asked:\\n\\nWhere should it be kept?\\n- in their own words: \
                  On paper\\nWhich of these too?\\n- Neither\\n\\n(This answers what you asked, and \
                  allows nothing.)";
    assert_eq!(lead.told(answer), 1, "{}", lead.heard());
    // A person's word, not another agent's.
    assert_eq!(lead.told("from another agent"), 0);
    t.still().await;
    assert_eq!((t.closed(&q).len(), t.runs(&lead)), (1, 2));
}

/// A program may let its agent wait for a tool no longer than a minute: what its person is thinking
/// about does not go away for that.
#[tokio::test]
async fn a_program_that_gives_up_does_not_take_the_question_back() {
    let mut t = T::new().await;
    let mut brief = store();
    brief["quits"] = json!(400);
    let lead =
        t.agent("Lead", &acp(&[hear("go"), brief, sleep(1200), done(), prompted(), done()])).await;
    let run = t.prompt(&lead, "go").await;
    let q = t.wondered().await;
    t.hear_for(Duration::from_millis(1000)).await;
    assert!(t.closed(&q).is_empty());
    // It is at work again, whoever still has to answer.
    assert_eq!(last_state(&t.log, &lead), Some(AgentState::Running));
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    t.says_to(&q, both()).await;
    assert_eq!(t.next_end(&lead).await, Outcome::Completed);
    assert_eq!(lead.told("My answer to what you asked"), 1);
    t.until_closed(&q).await;
    assert_eq!(t.closed(&q), [(Closed::Answered, both())]);
}

/// Nobody can answer what was asked before the host ended: that is said, and nothing begins by it.
#[tokio::test]
async fn a_question_ends_with_its_host() {
    let mut t = T::new().await;
    t.patience(200).await;
    let lead = t.agent("Lead", &acp(&[hear("go"), store(), done()])).await;
    let run = t.prompt(&lead, "go").await;
    let q = t.wondered().await;
    t.end_of(&run).await;
    let began = std::time::Instant::now();
    t.restart().await;
    assert!(began.elapsed() < Duration::from_secs(8), "it does not hold up the host's end");
    let all = crate::common::history(&t.f, &t.s);
    let ends: Vec<_> = all
        .iter()
        .filter_map(|b| match b {
            Body::QuestionClosed { question, how, .. } if *question == q.id => Some(*how),
            _ => None,
        })
        .collect();
    assert_eq!(ends, [Closed::Expired]);
    let late = t.says(&q, &q.digest, both());
    assert_eq!(refused(t.c.call(late).await).code, ErrorCode::NotFound);
    assert!(t.waiting().await.iter().all(|w| w.need != Need::Question));
}

/// Whoever is stopped waits for nothing more, whether it waits in the tool or not.
#[tokio::test]
async fn who_is_stopped_asks_nothing_more() {
    let mut t = T::new().await;
    t.patience(1500).await;
    let [working, cancelled] = stopped();
    let one = store();
    let lead = t
        .agent("Lead", &acp(&[hear("go"), one.clone(), words("on"), one, working, cancelled]))
        .await;
    let run = t.prompt(&lead, "go").await;
    let (a, b) = (t.wondered().await, t.wondered().await);
    assert!(t.closed(&a).is_empty());
    t.c.call(Call::Cancel { session: t.s.clone(), run: run.clone() }).await.unwrap();
    assert_eq!(t.end_of(&run).await, Outcome::Cancelled);
    assert_eq!(
        (t.until_closed(&a).await, t.until_closed(&b).await),
        (Closed::Expired, Closed::Expired)
    );
    t.still().await;
    assert_eq!(last_state(&t.log, &lead), Some(AgentState::Paused));
    assert_eq!(t.runs(&lead), 1);
}

/// Three at once, one after another in time; and none outside a run.
#[tokio::test]
async fn not_too_many_and_not_from_nowhere() {
    let mut t = T::new().await;
    t.patience(50).await;
    let four = turn(&[store(), store(), store(), store()]);
    let lead = t.agent("Lead", &acp(&[four, vec![sleep(300), store()]].concat())).await;
    let run = t.prompt(&lead, "go").await;
    t.end_of(&run).await;
    for _ in 0..200 {
        if lead.used().len() == 5 {
            break;
        }
        t.hear_for(Duration::from_millis(50)).await;
    }
    let used = lead.used();
    let why = "Not asked: 3 of your questions wait for an answer already.";
    assert_eq!(used[3], (why.to_owned(), false));
    // Its three wait still.
    assert_eq!((&used[4].0, t.questions()), (&why.to_owned(), 3));
    for q in t.waiting().await.into_iter().filter_map(|w| w.question) {
        t.c.call(Call::QuestionDismiss { session: t.s.clone(), question: q }).await.unwrap();
    }
    let other = t.agent("Other", &acp(&[hear("go"), done(), sleep(300), store()])).await;
    let run = t.prompt(&other, "go").await;
    t.end_of(&run).await;
    while other.used().is_empty() {
        t.hear_for(Duration::from_millis(50)).await;
    }
    assert!(!other.used()[0].1 && other.last().contains("you are in no turn"), "{}", other.last());
    assert_eq!(t.questions(), 3);
}

/// What a started or told agent wants to know is its person's to say, not that of who gave it work.
#[tokio::test]
async fn a_childs_question_goes_to_the_person() {
    let mut t = T::new().await;
    let lead =
        t.agent("Lead", &acp(&turn(&[tell("Builder", "Build it."), wait(), words("known")]))).await;
    let builder = t.agent("Builder", &acp(&turn(&[store(), words("built")]))).await;
    let run = t.prompt(&lead, "go").await;
    let q = t.wondered().await;
    assert_eq!(q.agent, builder.id);
    t.says_to(&q, both()).await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let lead: &A = &lead;
    let told = format!("{}{:?}", lead.heard(), lead.used());
    assert!(!told.contains("Where should it be kept?"), "{told}");
}

impl T {
    /// Codex, as `bin/codex`: a scripted program that speaks as its app-server does.
    async fn codex(&mut self, more: &[Value]) -> A {
        let dir = std::fs::canonicalize(self.f.dir.path().join("bin")).unwrap();
        std::fs::copy(FAKE, dir.join("codex")).unwrap();
        let thread = json!({"thread": {"id": "th", "cliVersion": "1.2.3"}, "model": "m",
            "sandbox": {"type": "readOnly"}, "approvalPolicy": "on-request", "approvalsReviewer": "user"});
        let mut all = vec![
            json!({"hear": {"method": "initialize"}}),
            json!({"say": {"id": 0, "result": {"userAgent": "codex/1.2.3"}}}),
            json!({"hear": {"method": "initialized"}}),
            json!({"hear": {"method": "model/list"}}),
            json!({"say": {"id": 1, "result": {"data": []}}}),
            json!({"hear": {"method": "thread/start"}}),
            json!({"say": {"id": 2, "result": thread}}),
            json!({"hear": {"id": "limits", "method": "account/rateLimits/read"}}),
            json!({"hear": {"method": "turn/start"}, "as": "p"}),
            json!({"say": {"id": 3, "result": {"turn": {"id": "t1"}}}}),
        ];
        all.extend_from_slice(more);
        all.push(json!({"say": {"method": "turn/completed", "params": {"threadId": "th",
            "turn": {"id": "t1", "status": "completed", "error": null}}}}));
        let a = A { id: AgentId(String::new()), dir };
        self.then(&a, &all);
        let execution = Execution { harness: "codex".into(), ..Execution::default() };
        let call = Call::AgentAdd {
            session: self.s.clone(),
            name: "Codex".into(),
            execution,
            access: Access::Ask,
            trust: true,
            apart: false,
        };
        let v = self.c.call(call).await.unwrap();
        A { id: AgentId(v["agent"].as_str().unwrap().into()), ..a }
    }
}

/// By its own protocol, as OpenAI's repository has it: the same question, the same events.
#[tokio::test]
async fn what_codex_wants_to_know() {
    let mut t = T::new().await;
    let ask = json!({"say": {"id": "u1", "method": "item/tool/requestUserInput", "params": {
        "threadId": "th", "turnId": "t1", "itemId": "c", "isBlocking": true, "questions": [
            {"id": "db", "header": "Store", "question": "Which one?", "isOther": true, "options": [
                {"label": "SQLite", "description": "One file"}, {"label": "Postgres", "description": "A server"}]}]}}});
    let long = json!({"say": {"id": "u2", "method": "item/tool/requestUserInput", "params": {
        "threadId": "th", "turnId": "t1", "itemId": "c", "isBlocking": true, "questions": [
            {"id": "x", "header": "x".repeat(300), "question": "?", "options": null}]}}});
    let a = t
        .codex(&[
            ask,
            json!({"hear": {"id": "u1", "result": {"answers": {"db": {"answers": ["Something else"]}}}}}),
            long,
            json!({"hear": {"id": "u2", "error": {"code": -32602}}}),
        ])
        .await;
    let run = t.prompt(&a, "go").await;
    let q = t.wondered().await;
    assert_eq!((q.asks[0].id.as_str(), q.asks[0].text.as_str()), ("db", "Which one?"));
    t.says_to(&q, vec![pick("db", &[], Some("Something else"))]).await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    assert_eq!(t.closed(&q)[0].0, Closed::Answered);
    assert_eq!(t.questions(), 1);
    let why = "Codex wanted to ask something and was not let: its head has 300 bytes; more than 200 cannot be shown whole";
    assert!(t.log.iter().any(|b| matches!(b, Body::ItemEnded { text, .. } if text == why)));
}

/// Codex has Axiom's tools: it is told who else is here, and reaches them and its person.
#[tokio::test]
async fn codex_reaches_the_others_and_its_person() {
    let mut t = T::new().await;
    t.agent("Looker", &acp(&turn(&[words("It says hello.")]))).await;
    let a = t.codex(&[uses(json!({"do": "list"})), tell("Looker", "Look."), wait(), store()]).await;
    let run = t.prompt(&a, "go").await;
    let q = t.wondered().await;
    t.says_to(&q, both()).await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let used = a.used();
    assert!(used[0].0.contains("Looker ("), "{used:?}");
    assert!(used[2].0.contains("It says hello."), "{used:?}");
    assert!(used[3].0.contains("- Postgres"), "{used:?}");
    assert_eq!(
        a.told("You are Codex, one of the agents of this session. The others now: Looker."),
        1
    );
    // The key itself is nowhere in what it was told, and its command line says nothing of it.
    let heard = a.heard();
    let start = heard.lines().find(|l| l.contains("thread/start")).unwrap();
    let v: Value = serde_json::from_str(start).unwrap();
    let args = &v["params"]["config"]["mcp_servers.axiom"]["args"];
    assert!(args[1].as_str().is_some_and(|f| f.ends_with(".json")), "{args}");
    assert!(!heard.contains("\"grant\""));
    // Of what it told another, a person was asked once.
    let asked = t
        .log
        .iter()
        .filter(|b| matches!(b, Body::RequestOpened { subject, .. } if subject == "Looker: Look."));
    assert_eq!(asked.count(), 1);
}

/// An answer that could not be given to who asked is not said to have been: it was not heard, and
/// its person can say it again.
#[tokio::test]
async fn an_answer_that_reaches_nobody_is_not_called_given() {
    let mut t = T::new().await;
    t.patience(200).await;
    let (harness, a) = t.program(&acp(&[hear("go"), store(), done()])).await;
    let call = Call::AgentAdd {
        session: t.s.clone(),
        name: "Lead".into(),
        execution: Execution { harness, ..Execution::default() },
        access: Access::Ask,
        trust: true,
        apart: true,
    };
    let v = t.c.call(call).await.unwrap();
    let lead = A { id: AgentId(v["agent"].as_str().unwrap().into()), ..a };
    let run = t.prompt(&lead, "go").await;
    let q = t.wondered().await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    // Its copy of the folder is gone, and no other can be made.
    let copies = t.f.dir.path().join("home/.axiom-work");
    std::fs::remove_dir_all(&copies).unwrap();
    std::fs::write(&copies, "").unwrap();
    t.says_to(&q, both()).await;
    t.until_closed(&q).await;
    assert_eq!(t.closed(&q), [(Closed::Expired, both())]);
    assert_eq!((t.runs(&lead), lead.told("My answer")), (1, 0));
}

/// A host that would leave when nobody is there stays while a question is open, and leaves once it is
/// not: the question would be gone with it.
#[tokio::test]
async fn an_open_question_keeps_the_host() {
    let mut t = T::new().await;
    std::fs::write(t.f.dir.path().join("idle"), "300").unwrap();
    t.patience(100).await;
    let lead = t.agent("Lead", &acp(&[hear("go"), store(), done()])).await;
    let run = t.prompt(&lead, "go").await;
    let q = t.wondered().await;
    assert_eq!(t.end_of(&run).await, Outcome::Completed);
    let T { f, c, s, .. } = t;
    drop(c);
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let mut c = f.client().await;
    c.call(Call::QuestionDismiss { session: s, question: q.id }).await.unwrap();
    drop(c);
    let since = std::time::Instant::now();
    while f.paths.token().exists() {
        assert!(since.elapsed() < Duration::from_secs(10), "it stays for nothing");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
