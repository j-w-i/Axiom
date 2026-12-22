//! A person's own terminal, through the socket: typed into, read as a screen, kept, closed.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use axiom_host::{Config, client::Client};
use axiom_proto::*;

use crate::common;
use common::*;

async fn start(f: &Fixture) -> (Client, SessionId) {
    let w = f.dir.path().join("w");
    for d in ["w", "home"] {
        std::fs::create_dir(f.dir.path().join(d)).unwrap();
    }
    let mut c = Config::new(f.paths.clone());
    c.home = Some(f.dir.path().join("home"));
    c.shell = Some("/bin/sh".into());
    f.serve_with(c);
    let mut c = f.client().await;
    let w = Some(w.to_str().unwrap().to_owned());
    let v = c.call(Call::SessionCreate { title: "S".into(), workspace: w }).await.unwrap();
    (c, SessionId(v["session"].as_str().unwrap().into()))
}

fn text(s: &Screen) -> String {
    s.rows
        .iter()
        .map(|r| r.iter().map(|x| x.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Its screen once it shows `want`.
async fn until(c: &mut Client, t: &str, want: &str) -> Screen {
    let began = Instant::now();
    let mut seen = 0;
    loop {
        let v = c.call(Call::TerminalScreen { terminal: t.into(), seen }).await.unwrap();
        let s: Screen = serde_json::from_value(v).unwrap();
        if text(&s).contains(want) {
            return s;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "{want:?} not in {:?}", text(&s));
        seen = s.version;
    }
}

#[tokio::test]
async fn a_terminal_is_typed_into_and_read_as_a_screen() {
    let f = fixture();
    let (mut c, s) = start(&f).await;
    let open = Call::TerminalOpen {
        session: s.clone(),
        cols: 200,
        rows: 10,
        command: Some("echo $((6*7)) && pwd".into()),
    };
    let v = c.call(open).await.unwrap();
    let t = v["terminal"].as_str().unwrap().to_owned();
    let screen = until(&mut c, &t, "42").await;
    assert_eq!((screen.cols, screen.rows.len()), (200, 10));
    let w = std::fs::canonicalize(f.dir.path().join("w")).unwrap();
    until(&mut c, &t, w.to_str().unwrap()).await;
    // Colours arrive as colours, and what a program writes as such goes nowhere.
    c.call(Call::TerminalInput {
        terminal: t.clone(),
        text: "printf '\\033[31mred\\033[0m \\033]52;c;aGk=\\007ok\\n'\r".into(),
    })
    .await
    .unwrap();
    let screen = until(&mut c, &t, "red ok").await;
    let red = screen.rows.iter().flatten().find(|x| x.text == "red").expect("its own span");
    assert_eq!(red.fg.as_deref(), Some("1"));
    assert!(
        text(&screen).lines().any(|l| l == "red ok"),
        "the clipboard's part is gone: {}",
        text(&screen)
    );
    // Something runs in front: it is busy, and is not closed without a second word.
    c.call(Call::TerminalInput { terminal: t.clone(), text: "sleep 65\r".into() }).await.unwrap();
    let mut busy = false;
    for _ in 0..100 {
        let all: Vec<TerminalInfo> =
            serde_json::from_value(c.call(Call::Terminals {}).await.unwrap()).unwrap();
        busy = all.iter().any(|x| x.terminal == t && x.busy);
        if busy {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(busy);
    let no = refused(c.call(Call::TerminalClose { terminal: t.clone(), force: false }).await);
    assert_eq!(no.code, ErrorCode::Busy);
    c.call(Call::TerminalResize { terminal: t.clone(), cols: 80, rows: 20 }).await.unwrap();
    c.call(Call::TerminalClose { terminal: t.clone(), force: true }).await.unwrap();
    let runs = || {
        let o = std::process::Command::new("ps").args(["-axo", "args="]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).lines().any(|l| l.ends_with("sleep 65"))
    };
    let began = Instant::now();
    while runs() {
        assert!(began.elapsed() < Duration::from_secs(10), "what ran in it ends with it");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let call = Call::TerminalInput { terminal: t, text: "x".into() };
    assert_eq!(refused(c.call(call).await).code, ErrorCode::NotFound);
    for bad in [(1, 10), (10, 0), (2000, 10)] {
        let open =
            Call::TerminalOpen { session: s.clone(), cols: bad.0, rows: bad.1, command: None };
        assert!(c.call(open).await.is_err(), "{bad:?}");
    }
}

async fn open(c: &mut Client, s: &SessionId, command: &str) -> String {
    let command = (!command.is_empty()).then(|| command.to_owned());
    let open = Call::TerminalOpen { session: s.clone(), cols: 80, rows: 10, command };
    c.call(open).await.unwrap()["terminal"].as_str().unwrap().to_owned()
}
async fn all(c: &mut Client) -> Vec<TerminalInfo> {
    serde_json::from_value(c.call(Call::Terminals {}).await.unwrap()).unwrap()
}

#[tokio::test]
async fn a_program_that_does_not_read_holds_up_nobody() {
    let f = fixture();
    let (mut c, s) = start(&f).await;
    let t = open(&mut c, &s, "echo at-$((1+1)); sleep 66").await;
    until(&mut c, &t, "at-2").await;
    let line = format!("{}\n", "x".repeat(1000)).repeat(60);
    let mut said = None;
    for _ in 0..200 {
        let call = Call::TerminalInput { terminal: t.clone(), text: line.clone() };
        let one = tokio::time::timeout(LONG, c.call(call)).await.expect("it is answered");
        if let Err(axiom_host::client::ClientError::Refused(e)) = one {
            said = Some(e);
            break;
        }
    }
    assert_eq!(said.expect("it is full at some time").code, ErrorCode::Busy);
    // The same connection is answered, and it can be closed.
    assert!(all(&mut c).await.iter().any(|x| x.terminal == t && x.busy));
    c.call(Call::TerminalClose { terminal: t.clone(), force: true }).await.unwrap();
    #[cfg(target_os = "linux")]
    {
        let name = format!("typed-{}", t.split('_').nth(1).unwrap());
        let began = Instant::now();
        let there = || {
            std::fs::read_dir("/proc/self/task").unwrap().flatten().any(|e| {
                std::fs::read_to_string(e.path().join("comm")).is_ok_and(|n| n.trim() == name)
            })
        };
        while there() {
            assert!(began.elapsed() < LONG, "who types ends with the terminal");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[tokio::test]
async fn what_has_ended_can_be_read_until_its_room_is_needed() {
    let f = fixture();
    let (mut c, s) = start(&f).await;
    let first = open(&mut c, &s, "echo first-words; exit 3").await;
    let ended = async |c: &mut Client, t: &str| {
        let began = Instant::now();
        while all(c).await.iter().any(|x| x.terminal == t && x.ended.is_none()) {
            assert!(began.elapsed() < LONG);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    ended(&mut c, &first).await;
    let second = open(&mut c, &s, "exit 0").await;
    ended(&mut c, &second).await;
    // Another is opened: what was said last is there still.
    let mut more = vec![open(&mut c, &s, "").await];
    let screen = until(&mut c, &first, "first-words").await;
    assert_eq!(screen.ended.as_deref(), Some("ended: exit 3"));
    while all(&mut c).await.len() < 16 {
        more.push(open(&mut c, &s, "").await);
    }
    let there = |all: Vec<TerminalInfo>, t: &str| all.iter().any(|x| x.terminal == t);
    assert!(there(all(&mut c).await, &first) && there(all(&mut c).await, &second));
    // The first that ended goes first, and none that runs.
    more.push(open(&mut c, &s, "").await);
    assert!(!there(all(&mut c).await, &first) && there(all(&mut c).await, &second));
    more.push(open(&mut c, &s, "").await);
    let open = Call::TerminalOpen { session: s.clone(), cols: 80, rows: 10, command: None };
    assert!(refused(c.call(open).await).message.contains("16 terminals"));
    let now = all(&mut c).await;
    assert!(more.iter().all(|t| now.iter().any(|x| x.terminal == *t)));
}

#[tokio::test]
async fn a_program_with_the_whole_screen_is_told_of_and_answered() {
    let f = fixture();
    let (mut c, s) = start(&f).await;
    let t = open(&mut c, &s, "").await;
    // It asks where the cursor is, and shows the answer it reads.
    let program = "#!/bin/sh\nstty raw -echo\nprintf '\\033[?1049h\\033[?1002h\\033[?1006h\\033[4;7H\\033]2;evil\\007\\033[21t\\033[6n'\n\
        a=$(dd bs=1 count=6 2>/dev/null | tr -d '\\033')\nprintf '\\033[1;1Hgot %s.' \"$a\"\nsleep 67\n";
    std::fs::write(f.dir.path().join("w/asks.sh"), program).unwrap();
    let call = Call::TerminalInput { terminal: t.clone(), text: "sh asks.sh\r".into() };
    c.call(call).await.unwrap();
    let screen = until(&mut c, &t, "got [4;7R.").await;
    assert!(screen.alternate && screen.sgr, "{screen:?}");
    assert_eq!(screen.mouse, axiom_proto::terminal::Mouse::Drag);
    assert_eq!(screen.most_back, 0);
    c.call(Call::TerminalClose { terminal: t, force: true }).await.unwrap();
}
