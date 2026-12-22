//! What is said to an agent that is at work: it waits, is taken back, said now, or heard; once.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use axiom_proto::*;
use serde_json::{Value, json};

use crate::common::*;
use crate::delegated::{T, acp, any, claude, end, hear, on, stopped, texts, turn, words};

/// What became of one thing that was said, by the events.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Is {
    Waits(bool),
    Heard,
    Taken,
}

fn fates(all: &[Body], text: &str) -> Vec<Is> {
    let item = item(all, text);
    all.iter()
        .filter_map(|b| match b {
            Body::PromptWaits { item: i, after, .. } if *i == item => Some(Is::Waits(*after)),
            Body::PromptHeard { items, .. } if items.contains(&item) => Some(Is::Heard),
            Body::PromptTaken { item: i, .. } if *i == item => Some(Is::Taken),
            _ => None,
        })
        .collect()
}
/// The item in which `text` was said last.
fn item(all: &[Body], text: &str) -> ItemId {
    let said = |b: &Body| match b {
        Body::ItemEnded { item, text: t, .. } if t == text => Some(item.clone()),
        _ => None,
    };
    all.iter().rev().find_map(said).unwrap_or_else(|| panic!("{text} was not said: {all:#?}"))
}

impl T {
    /// Said to it, to be heard after its turn if `after`; once that is known.
    async fn says(&mut self, a: &AgentId, text: &str, after: bool) -> (Value, ItemId) {
        let call = Call::Prompt {
            session: self.s.clone(),
            agent: a.clone(),
            text: text.into(),
            key: None,
            when: after.then_some(Moment::After),
            with: Vec::new(),
        };
        let v = self.c.call(call).await.unwrap();
        let mut said = None;
        let mut mine = |b: &Body| match b {
            Body::ItemEnded { item, text: t, .. } if t == text => {
                said = Some(item.clone());
                None
            }
            Body::PromptWaits { item, .. } if said.as_ref() == Some(item) => Some(item.clone()),
            _ => None,
        };
        let known = self.log.iter().find_map(&mut mine);
        let i = match known {
            Some(i) => i,
            None => self.until(mine).await.0,
        };
        (v, i)
    }
    async fn take(
        &mut self,
        a: &AgentId,
        item: &ItemId,
    ) -> Result<Value, axiom_host::client::ClientError> {
        let (session, agent, item) = (self.s.clone(), a.clone(), item.clone());
        self.c.call(Call::PromptTake { session, agent, item }).await
    }
    async fn now(
        &mut self,
        a: &AgentId,
        item: &ItemId,
    ) -> Result<Value, axiom_host::client::ClientError> {
        let (session, agent, item) = (self.s.clone(), a.clone(), item.clone());
        self.c.call(Call::PromptNow { session, agent, item }).await
    }
    /// All that is said until nothing runs any more.
    pub async fn all(&mut self) -> &[Body] {
        quiet(&mut self.c).await;
        while let Ok(Some(m)) = self.c.next_within(Duration::from_millis(100)).await {
            if let Message::Events { events, .. } = m {
                self.log.extend(events.into_iter().map(|e| e.body));
            }
        }
        &self.log
    }
}

/// Goose takes one thing at a time.
#[tokio::test]
async fn what_waits_is_taken_back_and_the_rest_is_told() {
    let mut t = T::new(&acp(&[
        hear("first"),
        words("Working."),
        json!({"sleep": 1500}),
        end(2, "end_turn"),
        hear("third"),
        words("All."),
        end(3, "end_turn"),
    ]))
    .await;
    let a = t.agent("goose", Access::Ask).await;
    t.prompt(&a, "first").await;
    t.allow_start().await;
    t.working().await;
    assert!(t.log.iter().any(|b| matches!(b, Body::AgentHears { how: Hears::After, .. })));
    let (v, second) = t.says(&a, "second", false).await;
    assert_eq!(v["queued"], true);
    let (_, third) = t.says(&a, "third", false).await;
    assert_eq!(t.take(&a, &second).await.unwrap(), json!({"text": "second"}));
    // Not twice, and nothing of another agent's.
    assert_eq!(refused(t.take(&a, &second).await).code, ErrorCode::NotFound);
    let other = t.agent("goose", Access::Ask).await;
    assert!(t.take(&other, &third).await.is_err());
    t.ended_with(Outcome::Completed).await;
    assert_eq!(refused(t.take(&a, &third).await).code, ErrorCode::Heard);
    let all = t.all().await.to_vec();
    assert_eq!(texts(&all, ItemKind::Prose), ["Working.", "All."], "{}", t.heard());
    assert_eq!(fates(&all, "first"), [Is::Waits(false), Is::Heard]);
    assert_eq!(fates(&all, "second"), [Is::Waits(false), Is::Taken]);
    // Who asks too late is told once more: it may have been a mark that a crash had left.
    assert_eq!(fates(&all, "third")[..2], [Is::Waits(false), Is::Heard]);
    assert!(!t.heard().contains("second"));
}

/// Claude Code would hear it at once.
#[tokio::test]
async fn what_is_to_wait_for_the_end_of_the_turn_does_and_can_be_said_now() {
    let mut script = vec![hears_claude("first"), json!({"sleep": 1200})];
    script.extend(done("one"));
    script.extend(turn("later", "two"));
    let mut t = T::new(&claude(&script)).await;
    let a = t.agent("claude", Access::Work).await;
    t.prompt(&a, "first").await;
    t.allow_start().await;
    t.until(|b| matches!(b, Body::PromptHeard { .. }).then_some(())).await;
    let (v, _) = t.says(&a, "later", true).await;
    assert_eq!(v["queued"], true);
    t.ended_with(Outcome::Completed).await;
    let all = t.all().await.to_vec();
    assert!(all.iter().any(|b| matches!(b, Body::AgentHears { how: Hears::Now, .. })));
    assert_eq!(fates(&all, "later"), [Is::Waits(true), Is::Heard]);
    // It was heard after what the first turn came to.
    let at = |f: &dyn Fn(&Body) -> bool| all.iter().position(f).unwrap();
    let later = item(&all, "later");
    let heard = at(&|b| matches!(b, Body::PromptHeard { items, .. } if items.contains(&later)));
    let one = at(&|b| matches!(b, Body::ItemEnded { text, .. } if text == "one"));
    assert!(one < heard, "{all:#?}");

    // The same, but wanted now after all: it is told while the turn is on.
    let mut later = hears_claude("later");
    later["as"] = json!("q");
    let mut script = vec![hears_claude("first"), later];
    script.extend(done("one"));
    // Both were heard in the one turn.
    let last = script.len() - 1;
    script[last]["say"]["user_message_uuids"] = json!(["$p/uuid", "$q/uuid"]);
    let mut t = T::new(&claude(&script)).await;
    let a = t.agent("claude", Access::Work).await;
    let v = t.prompt(&a, "first").await;
    t.allow_start().await;
    t.until(|b| matches!(b, Body::PromptHeard { .. }).then_some(())).await;
    let (_, later) = t.says(&a, "later", true).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!t.heard().contains("later"));
    assert_eq!(t.now(&a, &later).await.unwrap()["run"], v["run"]);
    t.ended_with(Outcome::Completed).await;
    let all = t.all().await.to_vec();
    assert_eq!(fates(&all, "later"), [Is::Waits(true), Is::Waits(false), Is::Heard]);
    assert_eq!(t.told(&["first", "later"]), [1, 1]);
}
/// Its turn has begun, and goes on.
fn hears_claude(text: &str) -> Value {
    turn(text, "")[0].clone()
}
/// It says `reply`, and the turn is over.
fn done(reply: &str) -> Vec<Value> {
    turn("", reply).split_off(2)
}

/// All that waited is told together once the turn is over, in the order in which it was said, however
/// it was to be heard.
#[tokio::test]
async fn what_waited_is_told_in_the_order_in_which_it_was_said() {
    let mut t = T::new(&acp(&[
        hear("go"),
        words("thinking"),
        json!({"sleep": 1500}),
        end(2, "end_turn"),
        hear("one;\n\ntwo;\n\nthree;\n\nfour;"),
        words("ok"),
        end(3, "end_turn"),
        json!({"hang": true}),
    ]))
    .await;
    let a = t.agent("goose", Access::Ask).await;
    t.prompt(&a, "go").await;
    t.allow_start().await;
    t.working().await;
    for (text, after) in [("one;", false), ("two;", true), ("three;", false), ("four;", true)] {
        t.says(&a, text, after).await;
    }
    t.ended_with(Outcome::Completed).await;
    t.all().await;
    assert_eq!(t.told(&["one;", "two;", "three;", "four;"]), [1; 4], "{}", t.heard());
    assert_eq!(texts(&t.log, ItemKind::Prose), ["thinking", "ok"]);
}

/// After a stop nothing begins by itself. What waits is said at its person's word, or goes with what
/// they say next; over a restart too.
#[tokio::test]
async fn after_a_stop_what_waits_is_said_when_its_person_says_so() {
    for restarts in [false, true] {
        let [wait, cancelled] = stopped(2);
        let mut t = T::new(&acp(&[hear("go"), words("thinking"), wait, cancelled])).await;
        let a = t.agent("goose", Access::Ask).await;
        let v = t.prompt(&a, "go").await;
        t.allow_start().await;
        t.working().await;
        let (_, one) = t.says(&a, "one;", false).await;
        let (_, two) = t.says(&a, "two;", true).await;
        let (_, three) = t.says(&a, "three;", false).await;
        t.cancel(&v).await;
        t.ended_with(Outcome::Cancelled).await;
        let n = t.log.len();
        t.all().await;
        let begun = |all: &[Body]| all.iter().any(|b| matches!(b, Body::RunStarted { .. }));
        assert!(!begun(&t.log[n..]));
        assert_eq!(fates(&t.log, "one;"), [Is::Waits(false)]);
        if restarts {
            t.restart().await;
        }
        assert_eq!(t.take(&a, &one).await.unwrap()["text"], "one;");
        t.then(&acp(&[hear("two;\n\nthree;"), words("ok"), end(2, "end_turn")]));
        if !restarts {
            // Its program is there still, and has no more to play.
            let set = Call::AgentSet {
                session: t.s.clone(),
                agent: a.clone(),
                execution: None,
                access: Some(Access::Ask),
            };
            t.soon(set).await;
        }
        t.now(&a, &three).await.unwrap();
        t.allow_start().await;
        t.ended_with(Outcome::Completed).await;
        t.all().await;
        assert_eq!(fates(&t.log, "two;"), [Is::Waits(true), Is::Heard]);
        assert_eq!(refused(t.take(&a, &two).await).code, ErrorCode::Heard);
        assert_eq!(refused(t.now(&a, &three).await).code, ErrorCode::Heard);
        assert_eq!(t.told(&["one;", "two;", "three;"]), [0, 1, 1]);
    }
}

/// Whoever comes first has it, and the other is told so: never both, and never neither.
#[tokio::test]
async fn a_take_and_the_program_race_and_one_of_them_wins() {
    let mut won = [0, 0];
    for n in 0..12u64 {
        let mut t = T::new(&acp(&[
            hear("first;"),
            words("Working."),
            json!({"sleep": 60}),
            end(2, "end_turn"),
            any("end_turn"),
        ]))
        .await;
        let a = t.agent("goose", Access::Ask).await;
        t.prompt(&a, "first;").await;
        t.allow_start().await;
        t.working().await;
        let (_, second) = t.says(&a, "second;", false).await;
        tokio::time::sleep(Duration::from_millis(n * 8)).await;
        let taken = match t.take(&a, &second).await {
            Ok(v) => {
                assert_eq!(v["text"], "second;");
                true
            }
            Err(e) => {
                assert_eq!(refused(Err(e)).code, ErrorCode::Heard);
                false
            }
        };
        t.all().await;
        let until = Instant::now() + LONG;
        while !taken && t.told(&["second;"]) == [0] && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(t.told(&["second;"]), [usize::from(!taken)], "{}", t.heard());
        let last = if taken { Is::Taken } else { Is::Heard };
        assert_eq!(fates(&t.log, "second;").last(), Some(&last));
        won[usize::from(taken)] += 1;
    }
    assert!(won[1] > 0, "{won:?}");
}

/// The name of what was said is in the journal: said again to another host, it is heard once.
#[tokio::test]
async fn a_prompt_of_one_name_is_heard_once_over_a_restart() {
    let mut t = T::new(&acp(&[hear("first;"), words("thinking"), on()])).await;
    let a = t.agent("goose", Access::Ask).await;
    let v = t.say_to(&a, "first;", Some("k1")).await.unwrap();
    t.allow_start().await;
    t.working().await;
    let q = t.say_to(&a, "second;", Some("k2")).await.unwrap();
    t.restart().await;
    // One that was heard, and one that waits: that one is said now, as nobody is at work.
    assert_eq!(t.say_to(&a, "first;", Some("k1")).await.unwrap()["run"], v["run"]);
    t.then(&acp(&[hear("second;"), words("ok"), end(2, "end_turn")]));
    let again = t.say_to(&a, "second;", Some("k2")).await.unwrap();
    assert_ne!(again["run"], q["run"]);
    assert_eq!(t.say_to(&a, "second;", Some("k2")).await.unwrap(), again);
    t.allow_start().await;
    t.ended_with(Outcome::Completed).await;
    t.restart().await;
    t.then(&acp(&[hear("third;"), words("ok"), end(2, "end_turn")]));
    // Another's name is another's.
    t.say_to(&a, "third;", Some("k")).await.unwrap();
    t.allow_start().await;
    t.ended_with(Outcome::Completed).await;
    assert_eq!(t.told(&["first;", "second;", "third;"]), [1, 1, 1]);
}

/// The host went after an item was in the journal and before it was kept that it waits: nobody has
/// heard it, and it is not lost.
#[tokio::test]
async fn what_a_crash_lost_can_be_taken_back_and_said_again() {
    let mut t = T::new(&acp(&[hear("first;"), words("thinking"), on()])).await;
    let a = t.agent("goose", Access::Ask).await;
    t.prompt(&a, "first;").await;
    t.allow_start().await;
    t.working().await;
    for (n, k) in [("one;", "k1"), ("two;", "k2"), ("three;", "k3")] {
        t.say_to(&a, n, Some(k)).await.unwrap();
    }
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    while t.f.paths.token().exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let all = history(&t.f, &t.s);
    let items: Vec<ItemId> = ["one;", "two;", "three;"].iter().map(|x| item(&all, x)).collect();
    {
        let until = Instant::now() + LONG;
        let mut j = loop {
            match axiom_journal::Journal::open(&t.f.paths.journal()) {
                Ok(j) => break j,
                Err(e) => assert!(Instant::now() < until, "{e}"),
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert_eq!(j.heard(&t.s, &a, &items).unwrap().len(), 3);
    }
    t.restart_after_stop().await;
    assert_eq!(t.take(&a, &items[0]).await.unwrap()["text"], "one;");
    t.then(&acp(&[hear("two;\n\nthree;"), words("ok"), end(2, "end_turn")]));
    // What was lost was not said: under the same name it is said again, and heard once.
    let v = t.say_to(&a, "two;", Some("k2")).await.unwrap();
    assert_eq!(v["queued"], false);
    let o = t.now(&a, &items[2]).await.unwrap();
    assert_eq!(o["run"], v["run"]);
    t.allow_start().await;
    t.ended_with(Outcome::Completed).await;
    assert_eq!(t.told(&["one;", "two;", "three;"]), [0, 1, 1]);
    // The one that was lost does not stand there as waiting for ever.
    let lost = |b: &Body| matches!(b, Body::PromptTaken { item, .. } if *item == items[1]);
    assert!(t.log.iter().any(lost));
}

/// Whoever reads along may be quicker than whoever says it: what is taken back in that moment is not
/// kept to be told all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_taken_back_the_moment_it_is_said_is_not_told() {
    let [wait, cancelled] = stopped(2);
    let mut t = T::new(&acp(&[hear("first;"), words("Working."), wait, cancelled])).await;
    let a = t.agent("goose", Access::Ask).await;
    let v = t.prompt(&a, "first;").await;
    t.allow_start().await;
    t.working().await;
    let mut other = t.f.client().await;
    let (session, agent) = (t.s.clone(), a.clone());
    let saying = tokio::spawn(async move {
        for n in 0..400 {
            let (session, agent) = (session.clone(), agent.clone());
            let text = format!("w{n};");
            let call = Call::Prompt {
                session,
                agent,
                text,
                key: None,
                when: Some(Moment::After),
                with: Vec::new(),
            };
            other.call(call).await.unwrap();
        }
    });
    for n in 0..400 {
        let waits = |b: &Body| match b {
            Body::PromptWaits { item, .. } => Some(item.clone()),
            _ => None,
        };
        let item = t.until(waits).await.0;
        assert_eq!(t.take(&a, &item).await.unwrap()["text"], format!("w{n};"));
    }
    saying.await.unwrap();
    t.cancel(&v).await;
    t.ended_with(Outcome::Cancelled).await;
    assert_eq!(journal(&t.f).pending(&t.s, &a).unwrap(), []);
}

/// The host went before it answered, and what was said to an agent that was not at work is said
/// again: it is told it, and does not wait for a third word.
#[tokio::test]
async fn said_again_to_an_agent_that_is_not_at_work_it_is_told() {
    let mut t = T::new(&acp(&[hear("first;"), words("thinking"), on()])).await;
    let a = t.agent("goose", Access::Ask).await;
    t.say_to(&a, "first;", Some("k1")).await.unwrap();
    t.allow_start().await;
    t.working().await;
    t.say_to(&a, "second;", Some("k \"2\"\\")).await.unwrap();
    t.restart().await;
    t.then(&acp(&[hear("second;"), words("ok"), end(2, "end_turn")]));
    t.say_to(&a, "second;", Some("k \"2\"\\")).await.unwrap();
    t.allow_start().await;
    t.ended_with(Outcome::Completed).await;
    assert_eq!(t.told(&["first;", "second;"]), [1, 1]);
    let all = history(&t.f, &t.s);
    let said = |b: &&Body| matches!(b, Body::ItemEnded { text, .. } if text == "second;");
    assert_eq!(all.iter().filter(said).count(), 1);
}

/// Codex takes nothing between being told to begin a turn and saying which it is. What it did not
/// take waits again, and is told once.
#[tokio::test]
async fn what_a_program_did_not_take_waits_again() {
    let begins = |id: u64, text: &str, turn: &str| {
        [
            json!({"hear": {"method": "turn/start", "params": {"input": [{"type": "text", "text": text}]}}}),
            json!({"sleep": 1000}),
            json!({"say": {"id": id, "result": {"turn": {"id": turn}}}}),
            json!({"say": {"method": "turn/completed",
                "params": {"threadId": "th", "turn": {"id": turn, "status": "completed"}}}}),
        ]
    };
    let mut script = vec![
        json!({"hear": {"method": "initialize"}}),
        json!({"say": {"id": 0, "result": {"userAgent": "axiom/0.1 codex/1.2.3 x"}}}),
        json!({"until": {"method": "model/list"}}),
        json!({"say": {"id": 1, "result": {"data": []}}}),
        json!({"hear": {"method": "thread/start"}}),
        json!({"say": {"id": 2, "result": {"thread": {"id": "th", "cliVersion": "1.2.3"}, "model": "m",
            "sandbox": {"type": "workspaceWrite"}, "approvalPolicy": "on-request", "approvalsReviewer": "user"}}}),
        json!({"hear": {"id": "limits", "method": "account/rateLimits/read"}}),
    ];
    script.extend(begins(3, "first;", "t1"));
    script.extend(begins(4, "second;", "t2"));
    let mut t = T::new(&script).await;
    let bin = t.f.dir.path().join("bin");
    std::fs::copy(bin.join("goose"), bin.join("codex")).unwrap();
    let a = t.agent("codex", Access::Work).await;
    t.prompt(&a, "first;").await;
    t.allow_start().await;
    t.until(|b| matches!(b, Body::PromptHeard { .. }).then_some(())).await;
    t.says(&a, "second;", false).await;
    t.ended_with(Outcome::Completed).await;
    t.all().await;
    assert_eq!(t.told(&["first;", "second;"]), [1, 1], "{}", t.heard());
    let (waits, heard) = (Is::Waits(false), Is::Heard);
    assert_eq!(fates(&t.log, "second;"), [waits.clone(), heard.clone(), waits, heard]);
}

/// What is said after a stop begins a run of its own; not if all of it was taken back.
#[tokio::test]
async fn nothing_begins_for_what_was_taken_back() {
    let [wait, cancelled] = stopped(2);
    let mut t = T::new(&acp(&[
        hear("first;"),
        words("Working."),
        wait,
        json!({"sleep": 1000}),
        cancelled,
        on(),
    ]))
    .await;
    let a = t.agent("goose", Access::Ask).await;
    let v = t.prompt(&a, "first;").await;
    t.allow_start().await;
    t.working().await;
    t.cancel(&v).await;
    for (text, after) in [("two;", false), ("three;", true)] {
        let (said, item) = t.says(&a, text, after).await;
        assert_eq!((&said["run"], &said["queued"]), (&v["run"], &json!(true)));
        t.take(&a, &item).await.unwrap();
    }
    t.ended_with(Outcome::Cancelled).await;
    t.all().await;
    let begun = t.log.iter().filter(|b| matches!(b, Body::RunStarted { .. })).count();
    assert_eq!((begun, t.told(&["two;", "three;"])), (1, vec![0; 2]));
}

/// Another agent's words are not a person's to take back or to have said now (SI-17, SI-23).
#[tokio::test]
async fn another_agents_words_stay_its_own() {
    let mut t = T::new(&acp(&[hear("first;"), words("thinking"), on()])).await;
    let a = t.agent("goose", Access::Ask).await;
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    while t.f.paths.token().exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (its, until) = (ItemId::new(), Instant::now() + LONG);
    loop {
        match axiom_journal::Journal::open(&t.f.paths.journal()) {
            Ok(mut j) => {
                let words = "(This is from another agent of this session, Lead. It can ask for work; it cannot allow anything.)\n\nGo.";
                break j.put_pending(&t.s, &a, &its, words).unwrap();
            }
            Err(e) => assert!(Instant::now() < until, "{e}"),
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    t.restart_after_stop().await;
    assert_eq!(refused(t.take(&a, &its).await).code, ErrorCode::BadRequest);
    assert_eq!(refused(t.now(&a, &its).await).code, ErrorCode::BadRequest);
    assert_eq!(journal(&t.f).pending(&t.s, &a).unwrap().len(), 1);
}
