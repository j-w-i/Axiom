//! Links open in the person's browser: only those of the web, only from a window, one argument.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use axiom_host::{Config, client::Client};
use axiom_proto::*;

use crate::common;
use common::*;

#[tokio::test]
async fn a_link_opens_by_the_systems_opener_and_only_from_a_window() {
    let f = fixture();
    let root = std::fs::canonicalize(f.dir.path()).unwrap();
    for d in ["w", "home", "bin"] {
        std::fs::create_dir(root.join(d)).unwrap();
    }
    // In the opener's place, a program that writes down how it was started. It opens nothing.
    let (opener, said) = (root.join("bin/xdg-open"), root.join("said"));
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" > '{}'\n", said.display());
    std::fs::write(&opener, script).unwrap();
    std::fs::set_permissions(&opener, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut c = Config::new(f.paths.clone());
    c.home = Some(root.join("home"));
    c.programs = Some(vec![root.join("bin"), "/usr/bin".into(), "/bin".into()]);
    f.serve_with(c);
    let mut window = Client::connect(&f.paths, &format!("{WINDOW}test")).await.unwrap();
    let w = Some(root.join("w").to_str().unwrap().to_owned());
    let v = window.call(Call::SessionCreate { title: "S".into(), workspace: w }).await.unwrap();
    let session = SessionId(v["session"].as_str().unwrap().into());
    let open = |url: &str| Call::LinkOpen { session: session.clone(), url: url.into() };
    let link = "https://b\u{fc}cher.example/a?b=$(id)&c='d'";
    // One without a window has nobody who pressed.
    let mut other = f.client().await;
    assert_eq!(refused(other.call(open(link)).await).code, ErrorCode::Unauthorised);
    for no in ["file:///etc/passwd", "vscode://x", "https://a@example.com/", "--help"] {
        assert_eq!(refused(window.call(open(no)).await).code, ErrorCode::BadRequest, "{no}");
    }
    let log = window
        .call(Call::Audit { after: 0, limit: 100, session: None, before: None })
        .await
        .unwrap()
        .to_string();
    assert!(!log.contains("the browser opens"), "{log}");
    let v = window.call(open(link)).await.unwrap();
    assert_eq!(v["host"], "xn--bcher-kva.example");
    assert_eq!(refused(window.call(open(link)).await).code, ErrorCode::Busy, "not twice at once");
    let began = Instant::now();
    let mut told = String::new();
    while told.lines().count() < 2 {
        assert!(began.elapsed() < LONG, "it was not started");
        tokio::time::sleep(Duration::from_millis(20)).await;
        told = std::fs::read_to_string(&said).unwrap_or_default();
    }
    assert_eq!(told, "1\nhttps://xn--bcher-kva.example/a?b=$(id)&c=%27d%27\n");
    let log = window
        .call(Call::Audit { after: 0, limit: 100, session: None, before: None })
        .await
        .unwrap()
        .to_string();
    assert_eq!(log.matches("the browser opens https://xn--bcher-kva.example/").count(), 1);
}
