//! What was said is found again: and only that, whatever it is and whatever is asked.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use axiom_journal::{Journal, Reader};
use axiom_proto::*;

struct T {
    d: tempfile::TempDir,
    j: Journal,
    at: u64,
}

impl T {
    fn new() -> Self {
        let d = tempfile::tempdir().unwrap();
        let j = Journal::open(&d.path().join("j")).unwrap();
        Self { d, j, at: 0 }
    }
    fn path(&self) -> std::path::PathBuf {
        self.d.path().join("j")
    }
    fn session(&mut self, id: &str, title: &str) -> SessionId {
        let s = SessionId(id.into());
        self.at += 1;
        self.j.create(&s, title, Some("/home/me/lantern"), self.at).unwrap();
        s
    }
    fn say(&mut self, s: &SessionId, bodies: Vec<Body>) {
        let last = self.j.session(s).unwrap().unwrap().last_seq;
        self.at += 1;
        let at = self.at;
        let events: Vec<_> =
            (last + 1..).zip(bodies).map(|(seq, body)| Event { seq, at, body }).collect();
        self.j.append(s, &events).unwrap();
    }
    fn item(&mut self, s: &SessionId, item: &str, kind: ItemKind, name: &str, text: &str) {
        self.say(s, vec![begins(item, kind, name)]);
        self.say(s, vec![ends(item, text)]);
    }
    fn find(&self, words: &str) -> Searched {
        find(&self.path(), words)
    }
    fn items(&self, words: &str) -> Vec<String> {
        items(&self.find(words))
    }
    /// As it was before there was an index.
    fn before(self) -> (tempfile::TempDir, std::path::PathBuf) {
        let p = self.path();
        drop(self.j);
        rusqlite::Connection::open(&p)
            .unwrap()
            .execute_batch(
                "drop table usage; drop table usage_run; drop table usage_total;
                 drop table usage_brought;
                 drop table said; drop table said_fts; drop table said_left; drop table gone;
                 pragma user_version=6;",
            )
            .unwrap();
        (self.d, p)
    }
}

fn begins(item: &str, kind: ItemKind, name: &str) -> Body {
    Body::ItemStarted {
        item: ItemId(item.into()),
        run: RunId("r".into()),
        agent: AgentId("a".into()),
        kind,
        name: name.into(),
        args: Some(serde_json::json!({"kind": "prompt", "x": "argument"})),
        args_cut: 0,
        key: None,
        with: Vec::new(),
    }
}
fn ends(item: &str, text: &str) -> Body {
    Body::ItemEnded {
        item: ItemId(item.into()),
        outcome: Outcome::Completed,
        text: text.into(),
        result: Some("a result".into()),
        result_cut: 0,
    }
}
fn find(p: &Path, words: &str) -> Searched {
    Reader::open(p).unwrap().search(words, 50).unwrap()
}
fn items(f: &Searched) -> Vec<String> {
    f.hits.iter().filter_map(|h| h.said.as_ref()).map(|p| p.item.0.clone()).collect()
}
/// What is marked, as it stands in the snippet.
fn marked(p: &FoundSaid) -> Vec<String> {
    let all: Vec<char> = p.snippet.chars().collect();
    p.marks.iter().map(|(a, b)| all[*a as usize..*b as usize].iter().collect()).collect()
}

#[test]
fn what_was_said_is_found_with_who_said_it_and_where() {
    let mut t = T::new();
    let (s, u) = (t.session("s", "Lamp"), t.session("u", "Other"));
    t.j.put_agent(&s, &AgentId("a".into()), r#"{"name":"Main"}"#).unwrap();
    t.j.put_agent(&u, &AgentId("a".into()), "not json").unwrap();
    t.item(&s, "i1", ItemKind::Prompt, "", "Where is the\n  retry   bug?");
    t.item(&u, "i2", ItemKind::Prose, "", "No Retries here");
    t.item(&s, "i3", ItemKind::Prose, "", "The RETRY of the bug is in `net.rs`");
    t.item(&s, "i4", ItemKind::Prompt, "Helper", "it is a helper's word");

    let f = t.find("retr");
    assert_eq!(items(&f), ["i3", "i2"], "one place of each session, the last first");
    assert!(!f.building && !f.more);
    let p = f.hits[0].said.clone().unwrap();
    assert_eq!((p.by.as_str(), f.hits[0].title.as_str()), ("Main", "Lamp"));
    assert_eq!(marked(&p), ["RETR"]);
    assert_eq!(f.hits[1].said.as_ref().unwrap().by, "Agent", "never taken for its person");

    let f = t.find("\"the\n  retry\" bug?");
    let p = f.hits[0].said.clone().unwrap();
    assert_eq!((p.item.0.as_str(), p.by.as_str()), ("i1", ""));
    assert_eq!(p.snippet, "Where is the retry bug?");
    assert_eq!(marked(&p), ["the retry", "bug?"]);
    assert_eq!(t.find("helper's").hits[0].said.as_ref().unwrap().by, "Helper");
    // Short ones narrow what the others find.
    assert_eq!(t.items("retry in"), ["i3"]);
    assert_eq!(t.items("retry zz"), [""; 0]);
    assert_eq!(t.items("in"), [""; 0]);
}

#[test]
fn what_is_likeliest_to_hold_a_secret_is_not_found() {
    let mut t = T::new();
    let s = t.session("s", "Lamp");
    for (i, kind) in [ItemKind::Tool, ItemKind::Reasoning, ItemKind::Notice].into_iter().enumerate()
    {
        t.item(&s, &format!("t{i}"), kind, "shell", "hunter2");
    }
    t.item(&s, "p", ItemKind::Prompt, "", "plain words");
    for w in ["hunter2", "argument", "result", "shell"] {
        assert_eq!(t.find(w).hits, [], "{w}");
    }
    // What was taken back is not there to be found.
    assert_eq!(t.items("plain"), ["p"]);
    t.say(&s, vec![Body::PromptTaken { agent: AgentId("a".into()), item: ItemId("p".into()) }]);
    assert_eq!(t.items("plain"), [""; 0]);
}

#[test]
fn whatever_is_written_is_words_and_nothing_else() {
    let mut t = T::new();
    let s = t.session("s", "100% \"Lamp\"");
    t.item(
        &s,
        "i",
        ItemKind::Prose,
        "",
        "a NEAR(b) OR c:\\x* ^body - \"quoted\" naïve Straße 你好世界",
    );
    for w in [
        "NEAR(b)",
        "c:\\x*",
        "^body",
        "*",
        "OR",
        "\"",
        "\"\"",
        "body:",
        "- -",
        "\0abc",
        "%",
        "_",
        "AND NOT",
        "\u{FDD0}\u{FDD1}",
        "e\u{301}\u{301}\u{301}",
    ] {
        t.find(w);
    }
    assert_eq!(t.items("NEAR(b) c:\\x* ^body"), ["i"]);
    assert_eq!(t.items("naive"), ["i"]);
    assert_eq!(t.items("你好世"), ["i"]);
    assert_eq!(t.items("body:"), [""; 0]);
    let called = |w| t.find(w).hits.iter().filter(|h| h.said.is_none()).count();
    assert_eq!((called("100%"), called("_"), called("lamp lantern"), called("home")), (1, 0, 1, 0));
    assert_eq!(called("   "), 0);
}

#[test]
fn a_snippet_is_short_and_its_marks_are_in_it() {
    let mut t = T::new();
    let s = t.session("s", "Lamp");
    let far = format!("{} needle {}", "é ".repeat(500), "needle ü".repeat(500));
    t.item(&s, "far", ItemKind::Prose, "", &far);
    let p = t.find("needle").hits[0].said.clone().unwrap();
    assert!(p.snippet.chars().count() <= SNIPPET, "{}", p.snippet.chars().count());
    assert!(p.snippet.starts_with('…') && p.snippet.ends_with('…'));
    assert!(p.marks.len() > 5);
    let all = marked(&p);
    assert!(all.iter().take(all.len() - 1).all(|m| m == "needle"), "{all:?}");
    // Words that hold the marks SQLite is given cost only where the marks are.
    t.item(&s, "odd", ItemKind::Prose, "", "\u{FDD1}\u{FDD0} thimble \u{FDD0}");
    assert_eq!(t.items("thimble"), ["odd"]);
    // Only the beginning of what is long is kept to be found, cut between characters.
    let long = format!("{}{}", "ü".repeat(200 << 10), "thimble");
    t.item(&s, "long", ItemKind::Prose, "", &long);
    assert_eq!(t.items("thimble"), ["odd"]);
    assert_eq!(t.items("üüü"), ["long"]);
}

#[test]
fn what_was_there_before_is_read_bit_by_bit_and_found_once() {
    let mut t = T::new();
    let (s, u) = (t.session("s", "Old"), t.session("u", "Newer"));
    for i in 0..700 {
        t.item(&s, &format!("s{i}"), ItemKind::Prose, "", &format!("lantern number {i}."));
    }
    t.item(&s, "back", ItemKind::Prompt, "", "regret");
    t.say(&s, vec![Body::PromptTaken { agent: AgentId("a".into()), item: ItemId("back".into()) }]);
    t.item(&u, "u", ItemKind::Prompt, "", "lantern of old");
    t.say(&u, vec![begins("open", ItemKind::Prose, "")]);
    let at = t.at;
    let (_d, p) = t.before();

    let mut j = Journal::open(&p).unwrap();
    assert!(find(&p, "lantern").building);
    // One that was open when the index came is found when it ends, and one that comes meanwhile.
    let last = j.session(&u).unwrap().unwrap().last_seq;
    j.append(&u, &[Event { seq: last + 1, at: at + 1, body: ends("open", "meanwhile") }]).unwrap();
    assert!(j.index_more().unwrap());
    assert_eq!(items(&find(&p, "lantern of")), ["u"], "the newest are read first");
    assert!(j.index_more().unwrap());
    // The host ends in the middle: it begins that session again.
    drop(j);
    let mut j = Journal::open(&p).unwrap();
    let mut n = 0;
    while j.index_more().unwrap() {
        n += 1;
    }
    assert!(n > 2, "in {n} turns");
    let f = find(&p, "lantern");
    assert!(!f.building);
    assert_eq!(items(&f), ["u", "s699"]);
    assert_eq!(items(&find(&p, "\"number 0.\"")), ["s0"]);
    assert_eq!(items(&find(&p, "meanwhile")), ["open"]);
    assert_eq!(items(&find(&p, "regret")), [""; 0]);
    let c = rusqlite::Connection::open(&p).unwrap();
    let said: i64 = c.query_row("select count(*) from said", [], |r| r.get(0)).unwrap();
    assert_eq!(said, 702);
    c.execute_batch("insert into said_fts(said_fts, rank) values('integrity-check', 1)").unwrap();
}

#[test]
fn what_goes_with_its_session_is_not_found() {
    let mut t = T::new();
    let s = t.session("s", "Lamp");
    t.item(&s, "i", ItemKind::Prose, "", "gone soon");
    assert!(t.j.delete(&s).unwrap());
    assert_eq!(t.find("gone").hits, []);
    let c = rusqlite::Connection::open(t.path()).unwrap();
    c.execute_batch("insert into said_fts(said_fts, rank) values('integrity-check', 1)").unwrap();
}

#[test]
fn a_damaged_index_costs_nobody_their_words() {
    let mut t = T::new();
    let s = t.session("s", "Lamp");
    t.item(&s, "i", ItemKind::Prose, "", "before");
    rusqlite::Connection::open(t.path())
        .unwrap()
        .execute_batch("update said_fts_data set block=x'ff'")
        .unwrap();
    // Opened again, as nothing of it is held in memory then.
    t.j = Journal::open(&t.path()).unwrap();
    t.item(&s, "i2", ItemKind::Prose, "", "after");
    assert_eq!(t.j.read(&s, 0, usize::MAX).unwrap().len(), 5);
    // Nor does it keep what is to go.
    let u = t.session("u", "Other");
    t.j.erase(&s, "Lamp", 1).unwrap();
    assert_eq!(t.items("before"), [""; 0]);
    t.item(&u, "i3", ItemKind::Prose, "", "again");
    assert_eq!(t.items("again"), ["i3"], "it is whole again");
}

#[test]
fn there_are_so_many_of_each() {
    let mut t = T::new();
    for i in 0..60 {
        let s = t.session(&format!("s{i}"), "Lamp");
        t.item(&s, "i", ItemKind::Prose, "", "the lamp");
    }
    let f = t.find("lamp");
    let said = f.hits.iter().filter(|h| h.said.is_some()).count();
    assert_eq!((f.hits.len(), said, f.more), (100, 50, true));
    assert_eq!(f.hits[0].session.0, "s59");
}

/// `cargo test --release -p axiom-journal --test search -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
#[allow(clippy::print_stdout)]
fn how_long_a_search_takes_among_a_hundred_thousand() {
    use std::time::Instant;
    let mut t = T::new();
    let words = [
        "lantern", "retry", "socket", "journal", "folder", "answer", "window", "agent", "commit",
        "branch", "review", "socket", "timer", "colour", "letter", "number",
    ];
    let mut x = 7u64;
    let mut next = || {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (x >> 33) as usize
    };
    let begin = Instant::now();
    for s in 0..200 {
        let id = t.session(&format!("s{s}"), "Some session");
        let mut events = Vec::new();
        for i in 0..500 {
            let item = format!("i{s}-{i}");
            let mut text = String::new();
            for _ in 0..60 {
                text.push_str(words[next() % words.len()]);
                text.push_str(&format!("{} ", next() % 1000));
            }
            events.push(begins(&item, ItemKind::Prose, ""));
            events.push(ends(&item, &text));
        }
        t.say(&id, events);
    }
    println!("written in {:?}", begin.elapsed());
    let mut r = Reader::open(&t.path()).unwrap();
    let mut took: Vec<_> = (0..200)
        .map(|i| {
            let w = words[next() % words.len()];
            let q = match i % 4 {
                0 => w.to_owned(),
                1 => format!("{w}{}", next() % 1000),
                2 => format!("{w} {}", words[next() % words.len()]),
                _ => format!("{w}{} {}{}", next() % 100, words[next() % words.len()], next() % 100),
            };
            let t = Instant::now();
            let f = r.search(&q, 50).unwrap();
            (t.elapsed(), q, f.hits.len(), f.more)
        })
        .collect();
    took.sort();
    println!("p50 {:?}, p95 {:?}, most {:?}", took[100], took[190], took[199]);
}
