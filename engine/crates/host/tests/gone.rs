//! A person deletes a session, through the real host: what goes, what stays, and what is asked first.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{path::Path, time::Duration};

use axiom_proto::*;

use crate::{common::*, copies::T};

const SECRET: &str = "swordfish-7731";

fn holds(d: &Path) -> bool {
    std::fs::read_dir(d).unwrap().flatten().any(|f| {
        if f.file_type().unwrap().is_dir() {
            return holds(&f.path());
        }
        let b = std::fs::read(f.path()).unwrap_or_default();
        b.windows(SECRET.len()).any(|w| w == SECRET.as_bytes())
    })
}

fn deletes(t: &T, title: &str, stop: bool, lose: bool) -> Call {
    Call::SessionDelete { session: t.s.clone(), title: title.into(), stop, lose }
}
async fn delete(t: &mut T, stop: bool, lose: bool) -> Deleted {
    let call = deletes(t, "S", stop, lose);
    serde_json::from_value(t.c.call(call).await.unwrap()).unwrap()
}
async fn sessions(t: &mut T) -> Vec<SessionInfo> {
    serde_json::from_value(t.c.call(Call::list()).await.unwrap()).unwrap()
}

#[tokio::test]
async fn it_goes_with_all_that_was_said_and_made() {
    let mut t = T::new().await;
    let a = t.agent("Lead", true).await;
    t.does(&a, &format!("echo {SECRET} > mine.txt")).await;
    let folder = t.f.dir.path().join("w");
    let data = t.f.paths.journal().parent().unwrap().to_owned();
    // A profile, as a browser would have left one.
    let profile = data.join("browsers").join(&t.s.0).join(&a.0);
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(profile.join("cookies"), SECRET).unwrap();
    assert!(holds(&data) && t.copy_of(&a).is_dir());
    let mut other = t.f.client().await;
    other.call(Call::Follow { session: t.s.clone(), after: 0 }).await.unwrap();

    // Another is meant: nothing is done, and nothing asked.
    let call = deletes(&t, "Another", true, true);
    assert_eq!(refused(t.c.call(call).await).code, ErrorCode::BadRequest);
    quiet(&mut t.c).await;
    // Its copy has a file that is nowhere else.
    let d = delete(&mut t, false, false).await;
    assert_eq!((d.gone, d.works), (false, false));
    assert_eq!((d.only[0].name.as_str(), d.only[0].files), ("Lead", Some(1)));
    assert_eq!(std::fs::read_to_string(t.copy_of(&a).join("mine.txt")).unwrap().trim(), SECRET);
    // It is as it was, and can be worked in.
    t.does(&a, "true").await;
    quiet(&mut t.c).await;

    assert!(delete(&mut t, false, true).await.gone);
    assert_eq!(sessions(&mut t).await, []);
    let follow = Call::Follow { session: t.s.clone(), after: 0 };
    assert_eq!(refused(t.c.call(follow).await).code, ErrorCode::NotFound);
    assert_eq!(refused(t.say(&a, "true").await).code, ErrorCode::NotFound);
    let waits = t.c.call(Call::Waiting {}).await.unwrap();
    assert_eq!(waits.as_array().unwrap().len(), 0, "{waits}");
    loop {
        let m = other.next_within(LONG).await.unwrap().expect("who follows is told");
        if let Message::Fault { fault, .. } = m {
            assert_eq!(fault, DELETED);
            break;
        }
    }
    assert!(!holds(&data), "nothing of it is in Axiom's own files");
    assert!(!t.copy_of(&a).parent().unwrap().exists() && !profile.parent().unwrap().exists());
    assert!(folder.is_dir(), "the folder is its person's");
    assert_eq!(journal(&t.f).gone().unwrap(), []);
    // The record says so, and not what it was called.
    let call = Call::Audit { after: 0, limit: 99, session: Some(t.s.clone()), before: None };
    let record = t.c.call(call).await.unwrap().to_string();
    assert!(record.contains("the session deleted"), "{record}");
    let again = deletes(&t, "S", true, true);
    assert_eq!(refused(t.c.call(again).await).code, ErrorCode::NotFound);
}

#[tokio::test]
async fn what_works_in_it_is_stopped_only_if_that_is_said() {
    let mut t = T::new().await;
    let a = t.agent("Lead", true).await;
    t.say(&a, "echo 1 > new.txt; /bin/sleep 60").await.unwrap();
    t.at_work(&a).await;
    let new = t.copy_of(&a).join("new.txt");
    while !new.exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let d = delete(&mut t, false, false).await;
    assert_eq!((d.gone, d.works, d.only.len()), (false, true, 1), "all there is to ask, at once");
    // One yes of two stops nothing.
    let d = delete(&mut t, true, false).await;
    assert_eq!((d.gone, d.works, d.only.len()), (false, false, 1));
    assert!(sessions(&mut t).await[0].running);
    assert!(delete(&mut t, true, true).await.gone);
    let status = t.c.call(Call::Status {}).await.unwrap();
    assert_eq!(status["runs"], 0);
    assert!(!new.exists());
}

/// The host ends after the journal has let it go, and before anything else has.
#[tokio::test]
async fn what_was_left_is_removed_by_the_next_host() {
    let mut t = T::new().await;
    let a = t.agent("Lead", true).await;
    t.does(&a, "echo 1 > new.txt").await;
    t.c.call(Call::Shutdown { force: true }).await.unwrap();
    while t.f.paths.token().exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let mut j = axiom_journal::Journal::open(&t.f.paths.journal()).unwrap();
    assert_eq!(j.erase(&t.s, "S", 1).unwrap(), std::slice::from_ref(&a));
    drop(j);
    assert!(t.copy_of(&a).exists());
    // What stands in its place meanwhile is not followed.
    let elsewhere = t.f.dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("kept"), "1").unwrap();
    std::os::unix::fs::symlink(&elsewhere, t.copy_of(&a).join("link")).unwrap();
    t.f.serve_with(T::config(&t.f));
    t.c = t.f.client().await;
    for _ in 0..200 {
        if journal(&t.f).gone().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(journal(&t.f).gone().unwrap(), []);
    assert!(!t.copy_of(&a).exists() && elsewhere.join("kept").exists());
    assert_eq!(sessions(&mut t).await, []);
}
