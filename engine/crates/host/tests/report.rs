//! How the host is, through the real socket.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use axiom_proto::*;

use crate::delegated::{T, claude, turn};

/// It is read by whoever it is given to (SI-3).
#[tokio::test]
async fn nothing_of_what_was_said_or_where_is_in_the_report() {
    let mut t = T::new(&claude(&turn("hunter2-words", "secret-answer"))).await;
    let session = t.s.clone();
    t.c.call(Call::SessionTitle { session, title: "Hidden-title".into() }).await.unwrap();
    let a = t.agent("claude", Access::Work).await;
    t.prompt(&a, "hunter2-words").await;
    t.allow_start().await;
    assert_eq!(t.ended().await.0, Outcome::Completed);
    let v = t.c.call(Call::HostReport {}).await.unwrap();
    let r: Report = serde_json::from_value(v.clone()).unwrap();
    assert!(r.wrong.is_empty(), "{r:?}");
    assert_eq!((r.clients, r.journal.sessions), (1, 1));
    assert!(r.journal.bytes > 0 && r.journal.schema > 0);
    assert!(r.harnesses.contains(&Runner { id: "claude".into(), found: true }));
    assert!(r.harnesses.contains(&Runner { id: "codex".into(), found: false }));
    assert!(r.text.contains("All is well."), "{}", r.text);
    let all = v.to_string();
    let folder = t.f.dir.path().to_str().unwrap().to_owned();
    for no in ["hunter2", "secret-answer", "Hidden-title", "Lead", folder.as_str()] {
        assert!(!all.contains(no), "{no}: {all}");
    }
}
