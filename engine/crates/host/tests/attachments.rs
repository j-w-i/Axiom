//! What a person gives an agent besides words: sent up, kept, said, read by the agent (decision 0038).
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use axiom_host::client::Client;
use axiom_proto::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;

use crate::common::*;
use crate::delegated::{T, acp, any, words};

/// Sent up in parts, as a client does it.
async fn up(c: &mut Client, name: &str, b: &[u8]) -> Attached {
    let v = c.call(Call::AttachBegin { name: name.into(), bytes: b.len() as u64 }).await.unwrap();
    let attachment = v["attachment"].as_str().unwrap().to_owned();
    for (i, p) in b.chunks(ATTACH_PART).enumerate() {
        let (at, data) = ((i * ATTACH_PART) as u64, STANDARD.encode(p));
        c.call(Call::AttachPart { attachment: attachment.clone(), at, data }).await.unwrap();
    }
    serde_json::from_value(c.call(Call::AttachEnd { attachment }).await.unwrap()).unwrap()
}

fn png() -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x07\0\0\0\x05".to_vec();
    b.resize(ATTACH_PART + 1000, 9);
    b
}

fn say(t: &T, agent: &AgentId, text: &str, key: &str, with: Vec<String>) -> Call {
    Call::Prompt {
        session: t.s.clone(),
        agent: agent.clone(),
        text: text.into(),
        key: Some(key.into()),
        when: None,
        with,
    }
}

/// The files that a text names to the agent.
fn paths(text: &str) -> Vec<PathBuf> {
    let note = &text[text.find(ATTACHED_NOTE).expect("a note")..];
    note.lines().skip(1).map(|l| l.rsplit_once(" (").unwrap().0.into()).collect()
}

#[tokio::test]
async fn an_agent_is_told_where_what_came_with_the_words_is_and_can_read_it() {
    let mut t = T::new(&acp(&[any("end_turn"), any("end_turn")])).await;
    let a = t.agent("goose", Access::Ask).await;
    let shot = up(&mut t.c, "/home/me/a shot.png", &png()).await;
    assert_eq!((shot.name.as_str(), shot.kind), ("a shot.png", AttachedKind::Image));
    assert_eq!((shot.width, shot.height), (Some(7), Some(5)));
    let log = up(&mut t.c, "log.txt", b"one\ntwo\n").await;
    let ids = vec![shot.attachment.clone(), log.attachment.clone()];
    // Said again because nobody answered, it is said once.
    let v = t.c.call(say(&t, &a, "Look", "k", ids.clone())).await.unwrap();
    assert_eq!(t.c.call(say(&t, &a, "Look", "k", ids.clone())).await.unwrap(), v);
    t.allow_start().await;
    t.ended_with(Outcome::Completed).await;
    let all = t.all().await.to_vec();
    let said: Vec<_> = all
        .iter()
        .filter_map(|b| match b {
            Body::ItemStarted { item, kind: ItemKind::Prompt, with, .. } => Some((item, with)),
            _ => None,
        })
        .collect();
    let [(item, with)] = said[..] else { panic!("{said:?}") };
    assert_eq!(*with, [shot.clone(), log.clone()]);
    let text = all
        .iter()
        .find_map(|b| match b {
            Body::ItemEnded { item: i, text, .. } if i == item => Some(text.clone()),
            _ => None,
        })
        .unwrap();
    assert!(text.starts_with("Look\n\n(From Axiom: "), "{text}");
    let files = paths(&text);
    assert!(files[0].ends_with("1-a_shot.png") && files[1].ends_with("2-log.txt"), "{text}");
    assert_eq!(std::fs::read(&files[0]).unwrap(), png());
    assert_eq!(std::fs::read(&files[1]).unwrap(), b"one\ntwo\n");
    // What it was told is what is in the journal.
    assert!(t.heard().contains(files[0].to_str().unwrap()), "{}", t.heard());
    // Not in what is kept of Axiom's own, nor in the folder it works in.
    assert!(!files[0].starts_with(t.f.paths.data.canonicalize().unwrap()));

    // To be shown, it is read in parts; also by a host of after.
    let mut got = Vec::new();
    loop {
        let call = Call::AttachRead { attachment: shot.attachment.clone(), at: got.len() as u64 };
        let p: AttachedPart = serde_json::from_value(t.c.call(call).await.unwrap()).unwrap();
        got.extend(STANDARD.decode(p.data).unwrap());
        if p.end {
            break;
        }
    }
    assert_eq!(got, png());
    // Files alone are enough to say.
    t.c.call(say(&t, &a, "", "l", vec![log.attachment])).await.unwrap();
    t.ended_with(Outcome::Completed).await;
    let all = t.all().await.to_vec();
    let last = all.iter().rev().find_map(|b| match b {
        Body::ItemEnded { text, .. } if text.starts_with(ATTACHED_NOTE) => Some(text.clone()),
        _ => None,
    });
    assert_eq!(paths(&last.unwrap()).len(), 1);
}

#[tokio::test]
async fn what_is_said_while_it_works_carries_them_too_and_is_taken_back_whole() {
    let mut t = T::new(&acp(&[
        crate::delegated::hear("go"),
        words("Working."),
        json!({"sleep": 1500}),
        crate::delegated::end(2, "end_turn"),
    ]))
    .await;
    let a = t.agent("goose", Access::Ask).await;
    t.prompt(&a, "go").await;
    t.allow_start().await;
    t.until(|b| matches!(b, Body::PromptHeard { .. }).then_some(())).await;
    let f = up(&mut t.c, "log.txt", b"one").await;
    let v = t.c.call(say(&t, &a, "and", "k", vec![f.attachment.clone()])).await.unwrap();
    assert_eq!(v["queued"], true);
    let (item, _) = t
        .until(|b| match b {
            Body::ItemStarted { item, with, .. } if !with.is_empty() => {
                assert_eq!(with[..], *std::slice::from_ref(&f));
                Some(item.clone())
            }
            _ => None,
        })
        .await;
    let call = Call::PromptTake { session: t.s.clone(), agent: a.clone(), item };
    let v = t.c.call(call).await.unwrap();
    assert!(v["text"].as_str().unwrap().starts_with("and\n\n(From Axiom: "), "{v}");
    t.ended_with(Outcome::Completed).await;
    assert!(!t.heard().contains("log.txt"));
    // It was said once, and can be again.
    t.c.call(Call::AttachDrop { attachment: f.attachment.clone() }).await.unwrap();
    t.c.call(Call::AttachRead { attachment: f.attachment, at: 0 }).await.unwrap();
}

#[tokio::test]
async fn what_is_not_there_or_too_much_is_said_to_nobody() {
    let mut t = T::new(&acp(&[any("end_turn")])).await;
    let a = t.agent("goose", Access::Ask).await;
    let f = up(&mut t.c, "a.txt", b"a").await.attachment;
    let half = t.c.call(Call::AttachBegin { name: "h".into(), bytes: 9 }).await.unwrap();
    let half = half["attachment"].as_str().unwrap().to_owned();
    for (with, code) in [
        (vec!["../../journal.db".to_owned()], ErrorCode::NotFound),
        (vec![half], ErrorCode::NotFound),
        (vec![f.clone(), f.clone()], ErrorCode::BadRequest),
        (vec![f.clone(); MOST_ATTACHED + 1], ErrorCode::BadRequest),
        (vec![], ErrorCode::BadRequest),
    ] {
        let r = t.c.call(say(&t, &a, "", "k", with)).await;
        assert_eq!(refused(r).code, code);
    }
    // Nothing is made for an agent that is not there.
    let nobody = AgentId("a_nobody".into());
    assert!(t.c.call(say(&t, &nobody, "", "k", vec![f.clone()])).await.is_err());
    assert!(!t.f.dir.path().join("data-scratch/a_nobody").exists());
    // A key is no attachment, whatever it is called.
    let k = b"-----BEGIN RSA PRIVATE KEY-----\n";
    let call = Call::AttachBegin { name: "notes.txt".into(), bytes: k.len() as u64 };
    let attachment = t.c.call(call).await.unwrap()["attachment"].as_str().unwrap().to_owned();
    let data = STANDARD.encode(k);
    t.c.call(Call::AttachPart { attachment: attachment.clone(), at: 0, data }).await.unwrap();
    let e = refused(t.c.call(Call::AttachEnd { attachment }).await);
    assert!(e.message.contains("looks like a key"), "{e:?}");
    let all = t.all().await;
    assert!(!all.iter().any(|b| matches!(b, Body::ItemStarted { .. })), "{all:#?}");
}

/// The words are all there is to it: they name the files still when another host tells them.
#[tokio::test]
async fn what_waits_names_its_files_still_after_the_host_was_gone() {
    let mut t =
        T::new(&acp(&[crate::delegated::hear("go"), words("Working."), crate::delegated::on()]))
            .await;
    let a = t.agent("goose", Access::Ask).await;
    t.prompt(&a, "go").await;
    t.allow_start().await;
    t.until(|b| matches!(b, Body::PromptHeard { .. }).then_some(())).await;
    // As many as may be, with names as long as they may be and that are longer in JSON.
    let mut ids = Vec::new();
    for _ in 0..MOST_ATTACHED {
        ids.push(up(&mut t.c, &"\"".repeat(120), b"one").await.attachment);
    }
    t.c.call(say(&t, &a, "and", "k", ids.clone())).await.unwrap();
    // One that was not said, and one that was still coming.
    let unsaid = up(&mut t.c, "other.txt", b"two").await;
    t.c.call(Call::AttachBegin { name: "half".into(), bytes: 9 }).await.unwrap();
    t.then(&acp(&[any("end_turn")]));
    t.restart().await;
    let kept = std::fs::read_dir(t.f.paths.data.join("attachments")).unwrap().count();
    assert_eq!(kept, 2, "what came in part is gone, and nothing else");
    t.c.call(Call::AttachRead { attachment: unsaid.attachment, at: 0 }).await.unwrap();
    // The same words under the same name: they waited, and are told now, once.
    t.c.call(say(&t, &a, "and", "k", ids)).await.unwrap();
    t.allow_start().await;
    t.ended_with(Outcome::Completed).await;
    let heard = t.heard();
    let told = heard.lines().rfind(|l| l.contains(ATTACHED_NOTE)).expect("it was told");
    assert_eq!(told.matches(ATTACHED_NOTE).count(), 1);
    let v: serde_json::Value = serde_json::from_str(told).unwrap();
    let text = v.pointer("/params/prompt/0/text").unwrap().as_str().unwrap();
    let files = paths(text);
    assert_eq!(files.len(), MOST_ATTACHED);
    let said = |b: &&Body| matches!(b, Body::ItemStarted { with, .. } if !with.is_empty());
    assert_eq!(history(&t.f, &t.s).iter().filter(said).count(), 1);
    assert_eq!(std::fs::read(&files[0]).unwrap(), b"one", "{text}");
}

/// What was given in a session goes when it is deleted (decision 0036): what is kept, and the copies
/// its agent was given.
#[tokio::test]
async fn what_was_given_goes_with_its_session() {
    let mut t = T::new(&acp(&[any("end_turn")])).await;
    let a = t.agent("goose", Access::Ask).await;
    let log = up(&mut t.c, "log.txt", b"one\ntwo\n").await;
    let unsaid = up(&mut t.c, "later.txt", b"later").await;
    t.c.call(say(&t, &a, "Look", "k", vec![log.attachment.clone()])).await.unwrap();
    t.allow_start().await;
    t.ended_with(Outcome::Completed).await;
    let all = t.all().await.to_vec();
    let text = all.iter().find_map(|b| match b {
        Body::ItemEnded { text, .. } if text.starts_with("Look") => Some(text.clone()),
        _ => None,
    });
    let copy = paths(&text.unwrap()).remove(0);
    assert!(copy.exists());
    let info: Vec<SessionInfo> =
        serde_json::from_value(t.c.call(Call::list()).await.unwrap()).unwrap();
    let title = info[0].title.clone();
    let gone = loop {
        let (session, title) = (t.s.clone(), title.clone());
        let call = Call::SessionDelete { session, title, stop: true, lose: true };
        let d: Deleted = serde_json::from_value(t.c.call(call).await.unwrap()).unwrap();
        if d.gone {
            break true;
        }
    };
    assert!(gone);
    let read = |id: &Attached| Call::AttachRead { attachment: id.attachment.clone(), at: 0 };
    assert!(t.c.call(read(&log)).await.is_err());
    assert!(!copy.exists(), "{copy:?}");
    let kept = std::fs::read_dir(t.f.paths.data.join("attachments")).unwrap().count();
    assert_eq!(kept, 1, "what nobody has said yet is not of that session");
    assert!(t.c.call(read(&unsaid)).await.is_ok());
    let list = std::fs::read_to_string(t.f.paths.data.join("attachments.json")).unwrap();
    assert!(!list.contains("log.txt"), "{list}");
}
