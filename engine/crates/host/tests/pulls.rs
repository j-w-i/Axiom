//! Pull requests, by a program in `gh`'s place. GitHub is never asked.
#![cfg(any(target_os = "macos", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{os::unix::fs::PermissionsExt, path::PathBuf};

use axiom_host::{Config, client::Client};
use axiom_proto::*;
use serde_json::json;

use crate::common;
use crate::repos::git;
use common::*;

/// A host, a repository whose remote is on github.com by its address, and a `gh` that answers with
/// the files `list`, `view` and `api`, and writes down how it was started and what it was told.
struct T {
    f: Fixture,
    c: Client,
    s: SessionId,
    root: PathBuf,
}

const GH: &str = r#"#!/bin/sh
at=$PWD
cd "$(dirname "$0")/.."
printf '%s\n' "$@" -- >> said
printf '%s\n' "$at" "$GH_PROMPT_DISABLED" "${GH_TOKEN:-none}" > env
if [ -e fails ]; then cat fails >&2; exit "$(cat code)"; fi
case "$1 $2" in
  "pr list") cat list ;;
  "pr view") cat view ;;
  "pr create") cat > body; echo "https://github.com/acme/app/pull/12" ;;
  *) cat api ;;
esac
"#;

impl T {
    async fn new() -> Self {
        let f = fixture();
        let root = std::fs::canonicalize(f.dir.path()).unwrap();
        for d in ["w", "home", "bin"] {
            std::fs::create_dir(root.join(d)).unwrap();
        }
        let gh = root.join("bin/gh");
        std::fs::write(&gh, GH).unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let w = root.join("w");
        git(&w, &["init", "-q", "-b", "main"]);
        std::fs::write(w.join("a.txt"), "one\n").unwrap();
        git(&w, &["add", "-A"]);
        git(&w, &["commit", "-q", "-m", "first"]);
        git(&w, &["remote", "add", "origin", "https://ada:s3cret@github.com/acme/app.git"]);
        git(&w, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(&w, &["checkout", "-q", "-b", "fix/cache"]);
        std::fs::write(w.join("a.txt"), "two\n").unwrap();
        git(&w, &["commit", "-q", "-a", "-m", "second"]);
        let mut c = Config::new(f.paths.clone());
        c.home = Some(root.join("home"));
        c.programs = Some(vec![root.join("bin"), "/usr/bin".into(), "/bin".into()]);
        f.serve_with(c);
        let mut c = f.client().await;
        let w = Some(w.to_str().unwrap().to_owned());
        let v = c.call(Call::SessionCreate { title: "S".into(), workspace: w }).await.unwrap();
        let s = SessionId(v["session"].as_str().unwrap().into());
        Self { f, c, s, root }
    }
    fn put(&self, name: &str, text: impl ToString) {
        std::fs::write(self.root.join(name), text.to_string()).unwrap();
    }
    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join(name)).unwrap_or_default()
    }
    fn pushed(&self) {
        git(&self.root.join("w"), &["update-ref", "refs/remotes/origin/fix/cache", "HEAD"]);
    }
    fn look(&self) -> Call {
        Call::PullLook { session: self.s.clone(), repository: None }
    }
    fn open(&self, title: &str, base: &str) -> Call {
        Call::PullOpen {
            session: self.s.clone(),
            repository: None,
            title: title.into(),
            body: "Why.\n--draft\n".into(),
            base: base.into(),
            draft: true,
        }
    }
    async fn record(&mut self) -> String {
        let all = Call::Audit { after: 0, limit: 100, session: None, before: None };
        self.c.call(all).await.unwrap().to_string()
    }
}

#[tokio::test]
async fn one_is_looked_at_as_github_has_it() {
    let mut t = T::new().await;
    t.put("list", "[]");
    let v: PullLook = serde_json::from_value(t.c.call(t.look()).await.unwrap()).unwrap();
    assert_eq!((v.on.as_str(), v.branch.as_str(), v.pull), ("acme/app", "fix/cache", None));
    // One of a stranger's fork has the same name and is another.
    t.put(
        "list",
        json!([
            {"number": 99, "state": "OPEN", "isCrossRepository": true},
            {"number": 12, "state": "CLOSED", "isCrossRepository": false},
            {"number": 11, "state": "OPEN", "isCrossRepository": false},
        ]),
    );
    t.put(
        "view",
        json!({
            "title": "Forget", "state": "OPEN", "isDraft": true, "baseRefName": "main",
            "headRefOid": "abc", "mergeable": "CONFLICTING",
            "statusCheckRollup": [
                {"__typename": "CheckRun", "name": "test", "workflowName": "CI",
                 "status": "COMPLETED", "conclusion": "SUCCESS", "detailsUrl": "https://github.com/x"},
                {"__typename": "StatusContext", "context": "lint", "state": "FAILURE",
                 "targetUrl": "file:///etc/passwd"},
            ],
            "comments": [{"id": "IC_1", "author": {"login": "ada"}, "body": "Nice.",
                          "createdAt": "2026-12-22T01:00:00Z"}],
            "reviews": [{"id": "R_1", "author": null, "body": "", "submittedAt": "2026-12-22T02:00:00Z"}],
        }),
    );
    t.put(
        "api",
        json!([{"id": 5, "user": {"login": "bob"}, "path": "a.txt", "line": 1,
                "body": "Too late.", "created_at": "2026-12-22T03:00:00Z"},
               {"id": 4, "user": {"login": "bob"}, "path": "b.txt", "line": null,
                "body": "Gone.", "created_at": "2026-12-22T00:00:00Z"}]),
    );
    std::fs::remove_file(t.root.join("said")).unwrap();
    let v: PullLook = serde_json::from_value(t.c.call(t.look()).await.unwrap()).unwrap();
    let p = v.pull.unwrap();
    assert_eq!((p.number, p.state, p.draft, p.conflicts), (11, PullState::Open, true, true));
    assert_eq!(p.url, "https://github.com/acme/app/pull/11");
    let checks: Vec<_> =
        p.checks.iter().map(|c| (c.name.as_str(), c.state, c.url.is_some())).collect();
    assert_eq!(
        checks,
        [("lint", CheckState::Failed, false), ("CI / test", CheckState::Passed, true)]
    );
    let said: Vec<_> = p
        .comments
        .iter()
        .map(|c| (c.author.as_str(), c.path.as_deref(), c.line, c.body.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("bob", Some("a.txt"), Some(1), "Too late."),
            ("ada", None, None, "Nice."),
            ("bob", Some("b.txt"), None, "Gone.")
        ]
    );
    // It is told which repository each time, and nothing that would change anything.
    let told = t.read("said");
    assert_eq!(told.matches("--repo=github.com/acme/app\n").count(), 2, "{told}");
    assert!(told.contains("--head=fix/cache\n") && told.contains("--method=GET\n"), "{told}");
    // Where no repository is, and with no key of ours.
    let env = t.read("env");
    let env: Vec<_> = env.lines().collect();
    assert!(!std::path::Path::new(env[0]).starts_with(t.root.join("w")), "{env:?}");
    assert!(env[0].starts_with('/') && !std::path::Path::new(env[0]).join(".git").exists());
    assert_eq!(env[1..], ["1", "none"]);
    let log = t.record().await;
    assert!(log.contains("gh asks github.com about fix/cache of acme/app"), "{log}");
    assert!(!log.contains("s3cret"), "{log}");
}

#[tokio::test]
async fn one_is_opened_once_all_of_it_is_there() {
    let mut t = T::new().await;
    let no = refused(t.c.call(t.open("Forget", "main")).await);
    assert!(no.message.contains("push first"), "{}", no.message);
    t.pushed();
    for (title, base, why) in [
        ("", "main", "its title"),
        ("a\nb", "main", "its title"),
        ("Forget", "--web", "no name of a branch"),
        ("Forget", "fix/cache", "itself"),
    ] {
        let no = refused(t.c.call(t.open(title, base)).await);
        assert!(no.message.contains(why), "{title:?} {base}: {}", no.message);
    }
    assert_eq!(t.read("said"), "", "gh was started for one that was refused");
    let v = t.c.call(t.open("--web Forget $(id)", "main")).await.unwrap();
    assert_eq!(v, json!({"number": 12, "url": "https://github.com/acme/app/pull/12"}));
    assert_eq!(
        t.read("said"),
        "pr\ncreate\n--repo=github.com/acme/app\n--head=fix/cache\n--base=main\n\
         --title=--web Forget $(id)\n--body-file=-\n--draft\n--\n"
    );
    assert_eq!(t.read("body"), "Why.\n--draft\n");
    let log = t.record().await;
    assert!(log.contains("fix/cache into main: --web Forget $(id)"), "{log}");
    // Another commit is not there yet.
    let w = t.root.join("w");
    git(&w, &["commit", "-q", "--allow-empty", "-m", "third"]);
    let no = refused(t.c.call(t.open("Forget", "main")).await);
    assert!(no.message.contains("1 of its commits"), "{}", no.message);
}

#[tokio::test]
async fn what_goes_wrong_is_said() {
    let mut t = T::new().await;
    t.put("fails", "To get started, run: gh auth login\n");
    t.put("code", 4);
    let no = refused(t.c.call(t.look()).await);
    assert!(no.message.contains("not signed in"), "{}", no.message);
    t.put("code", 1);
    t.put("fails", "\u{1b}[31mno such thing\u{1b}[0m\n");
    let no = refused(t.c.call(t.look()).await);
    assert_eq!(no.message, "gh: no such thing");
    std::fs::remove_file(t.root.join("fails")).unwrap();
    t.put("list", "<html>");
    let no = refused(t.c.call(t.look()).await);
    assert!(no.message.contains("not understood"), "{}", no.message);
    // More than is read is not waited for.
    t.put("list", "x".repeat(3 * 1024 * 1024));
    let began = std::time::Instant::now();
    let no = refused(t.c.call(t.look()).await);
    assert!(no.message.contains("more to say"), "{}", no.message);
    assert!(began.elapsed() < std::time::Duration::from_secs(20));
    let w = t.root.join("w");
    git(&w, &["remote", "set-url", "origin", "https://gitlab.com/acme/app"]);
    let no = refused(t.c.call(t.look()).await);
    assert!(no.message.contains("not on github.com"), "{}", no.message);
    git(&w, &["remote", "set-url", "origin", "git@github.com:acme/app"]);
    std::fs::remove_file(t.root.join("bin/gh")).unwrap();
    if !["/usr/bin/gh", "/bin/gh"].iter().any(|p| std::path::Path::new(p).exists()) {
        let no = refused(t.c.call(t.look()).await);
        assert!(no.message.contains("gh is needed"), "{}", no.message);
    }
    drop(t.f);
}
