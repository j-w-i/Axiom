//! A session is deleted with all that was said in it, and nothing else is.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use axiom_journal::{Error, Journal, Reader};
use axiom_proto::*;

const SECRET: &str = "swordfish-7731";

fn talk(j: &mut Journal, s: &SessionId, words: &str) {
    j.create(s, "Lamp", None, 1).unwrap();
    let (item, agent, run) = (ItemId("i".into()), AgentId("a".into()), RunId("r".into()));
    let all = [
        Body::ItemStarted {
            item: item.clone(),
            run,
            agent: agent.clone(),
            kind: ItemKind::Prompt,
            name: String::new(),
            args: None,
            args_cut: 0,
            key: None,
            with: Vec::new(),
        },
        Body::ItemDelta { item: item.clone(), text: words.into() },
        Body::ItemEnded {
            item: item.clone(),
            outcome: Outcome::Completed,
            text: words.into(),
            result: None,
            result_cut: 0,
        },
    ];
    // One by one, so that what came first is folded into what came last.
    for (seq, body) in (2..).zip(all) {
        j.append(s, &[Event { seq, at: seq, body }]).unwrap();
    }
    j.put_agent(s, &agent, "{}").unwrap();
    j.put_pending(s, &agent, &item, words).unwrap();
    j.heard(s, &agent, &[item]).unwrap();
    j.put_frames(s, &agent, &[(1, words.into())]).unwrap();
    j.put_unseen(s, &agent, "finished", words, 1).unwrap();
}

#[test]
fn nothing_of_it_is_left_in_the_files() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("j");
    let mut j = Journal::open(&p).unwrap();
    let (s, other) = (SessionId("s".into()), SessionId("other".into()));
    talk(&mut j, &s, &format!("the word is {SECRET} {}", "x".repeat(9000)));
    talk(&mut j, &other, "nothing of note");
    j.put_audit(1, r#"{"session":"s"}"#).unwrap();
    let holds = || {
        std::fs::read_dir(d.path()).unwrap().flatten().any(|f| {
            let b = std::fs::read(f.path()).unwrap();
            b.windows(SECRET.len()).any(|w| w == SECRET.as_bytes())
        })
    };
    assert!(holds());

    // Whoever means another is refused, and nothing is changed.
    assert!(matches!(j.erase(&s, "Lamp two", 9), Err(Error::Refused(_))));
    assert!(matches!(j.erase(&SessionId("n".into()), "Lamp", 9), Err(Error::NoSession(_))));
    assert_eq!(j.read(&s, 0, usize::MAX).unwrap().len(), 3);

    assert_eq!(j.erase(&s, "Lamp", 9).unwrap(), [AgentId("a".into())]);
    // One who reads keeps the file beside it for so long.
    let mut r = Reader::open(&p).unwrap();
    assert!(j.settle().unwrap());
    assert!(!holds());
    assert_eq!(j.session(&s).unwrap(), None);
    assert!(j.read(&s, 0, usize::MAX).unwrap().is_empty());
    assert_eq!(r.search(SECRET, 9).unwrap().hits, []);
    assert_eq!(r.unseen().unwrap().len(), 1);
    assert_eq!(r.search("nothing of note", 9).unwrap().hits.len(), 1);
    assert_eq!(r.audit(0, 9).unwrap().len(), 1, "the record stays");

    // What is left to do is known, also to the next host, and one of the name does not come between.
    assert_eq!(r.gone().unwrap(), [(s.clone(), vec![AgentId("a".into())])]);
    let begins = Event {
        seq: 1,
        at: 1,
        body: Body::SessionCreated { title: "Lamp".into(), workspace: None },
    };
    let agent = AgentId("b".into());
    assert!(j.bring(&s, std::slice::from_ref(&begins), &agent, "{}").is_err());
    j.cleaned(&s).unwrap();
    assert_eq!(r.gone().unwrap(), []);
    assert!(j.bring(&s, &[begins], &agent, "{}").unwrap());
}
