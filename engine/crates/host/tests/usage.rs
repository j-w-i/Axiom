//! What was used and what it cost, through the real socket: from what a program says to the sum.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use axiom_proto::*;

use crate::delegated::{T, claude, turn};

async fn sum(t: &mut T, by: UsageBy) -> UsageSum {
    let call = Call::UsageSum { from: 0, to: now_ms() + 1000, by, offset_minutes: None };
    serde_json::from_value(t.c.call(call).await.unwrap()).unwrap()
}

/// What Claude Code says is a running total, also over a restart of the host: said again as it
/// was, nothing was used.
#[tokio::test]
async fn what_a_program_says_it_used_is_added_up_once() {
    let mut t = T::new(&claude(&turn("go", "One."))).await;
    let a = t.agent("claude", Access::Work).await;
    assert_eq!(sum(&mut t, UsageBy::Day).await, UsageSum::default());
    for (n, words) in ["go", "more"].into_iter().enumerate() {
        if n > 0 {
            t.restart().await;
            t.script(&claude(&turn("more", "Two.")));
        }
        t.prompt(&a, words).await;
        t.allow_start().await;
        let (o, e, _) = t.ended().await;
        assert_eq!((o, e), (Outcome::Completed, None), "{}", t.heard());
        let s = sum(&mut t, UsageBy::Model).await;
        assert_eq!(s.rows.iter().map(|r| r.output).collect::<Vec<_>>()[0], Some(2), "{s:?}");
        let c = &s.all.costs;
        assert_eq!(c.len(), 1, "{s:?}");
        assert_eq!((c[0].amount, c[0].lane), (0.25, Lane::Program));
        assert_eq!(c[0].provenance, Provenance::Estimated);
        assert_eq!((s.all.runs, s.all.untold, s.all.unpriced), (n as u64 + 1, 0, 0));
    }
    let s = sum(&mut t, UsageBy::Account).await;
    assert_eq!((s.rows[0].harness.as_deref(), &s.rows[0].key), (Some("claude"), &None));
    let s = sum(&mut t, UsageBy::Session).await;
    assert_eq!((s.rows.len(), s.rows[0].name.as_deref()), (1, Some("S")));
    let day = sum(&mut t, UsageBy::Day).await.rows[0].key.clone().unwrap();
    assert_eq!((day.len(), &day[..2]), (10, "20"));
}
