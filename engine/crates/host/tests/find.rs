//! A search over all sessions, through the real host.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use axiom_proto::*;
use serde_json::json;

use crate::{
    common::*,
    sessions::{T, acp, end, hear, titles},
};

async fn find(t: &mut T, words: &str) -> Searched {
    let call = Call::SessionSearch { words: words.into(), limit: None };
    serde_json::from_value(t.c.call(call).await.unwrap()).unwrap()
}

fn says(text: &str) -> serde_json::Value {
    json!({"say": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1",
        "update": {"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}}}})
}

#[tokio::test]
async fn what_was_said_is_found_by_its_words() {
    let mut t = T::new().await;
    let (s, other) = (t.session("Lamp").await, t.session("Retries").await);
    let play = acp(&[
        hear("where is the \"lantern\""),
        says("In the **attic"),
        says("**, she says"),
        end(2),
    ]);
    let a = t.agent(&s, &play).await;
    t.prompt(&s, &a, "where is the \"lantern\"").await;
    t.answer(Answer::Once).await;
    // What an agent is told is found at once, what it answers when it has.
    let f = find(&mut t, "lantern").await;
    let said = f.hits[0].said.clone().unwrap();
    assert_eq!((&f.hits[0].session, said.by.as_str(), &said.agent), (&s, "", &a));
    assert_eq!(said.snippet, "where is the \"lantern\"");
    assert_eq!(said.marks, [(14, 21)]);
    let mut f = find(&mut t, "ATTIC**, she").await;
    for _ in 0..200 {
        if !f.hits.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        f = find(&mut t, "ATTIC**, she").await;
    }
    assert!(!f.hits.is_empty(), "{:?}", history(&t.f, &s));
    assert_eq!(f.hits[0].said.as_ref().unwrap().by, "Lead");
    assert!(!f.building && !f.more);

    // By what they are called now, and by their folder.
    assert_eq!(find(&mut t, "retries").await.hits[0].session, other);
    t.c.call(titles(&other, "Something else")).await.unwrap();
    assert_eq!(find(&mut t, "retries").await.hits, []);
    assert_eq!(find(&mut t, "w").await.hits.len(), 2, "both are in the folder w");

    let call = Call::SessionSearch { words: "x".repeat(501), limit: None };
    assert_eq!(refused(t.c.call(call).await).code, ErrorCode::BadRequest);
    let call = Call::SessionSearch { words: "w".into(), limit: Some(1) };
    let f: Searched = serde_json::from_value(t.c.call(call).await.unwrap()).unwrap();
    assert_eq!((f.hits.len(), f.more), (1, true));
}

/// A journal of before there was an index is read by the host by itself.
#[tokio::test]
async fn what_was_said_before_is_found_too() {
    let mut t = T::new().await;
    let s = t.session("Lamp").await;
    let a = t.agent(&s, &acp(&[hear("lantern"), end(2)])).await;
    t.prompt(&s, &a, "lantern").await;
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    while t.f.paths.token().exists() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    rusqlite::Connection::open(t.f.paths.journal())
        .unwrap()
        .execute_batch(
            "drop table said; drop table said_fts; drop table said_left; drop table gone; drop table usage; drop table usage_run; drop table usage_total; drop table usage_brought; pragma user_version=6;",
        )
        .unwrap();
    t.serve().await;
    for _ in 0..200 {
        let f = find(&mut t, "lantern").await;
        if !f.building {
            assert_eq!(f.hits[0].session, s);
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("it is never read to its end");
}
