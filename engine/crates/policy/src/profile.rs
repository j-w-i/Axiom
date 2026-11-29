//! What a sandbox is to allow, as data. `axiom-spawn` turns it into what the operating system
//! understands, or fails (SI-8). Made only here, so that certain things are never allowed whoever
//! asks: Axiom's own state (SI-12), what is protected (SI-11), writing to a whole home folder.

use crate::{
    caps::{Caps, Net, Reach},
    paths::{self, Place},
};

/// What is kept from every agent, whatever its capabilities say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keep {
    home: Place,
    own: Vec<Place>,
    secret: Vec<Place>,
}

/// Below the home folder: what signs a person in, and what others write down about them.
const SECRET: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".config/gcloud",
    ".config/gh",
    ".config/hub",
    ".config/op",
    ".config/rclone",
    ".config/sops",
    ".kube",
    ".docker/config.json",
    ".netrc",
    "_netrc",
    ".pgpass",
    ".my.cnf",
    ".git-credentials",
    ".config/git/credentials",
    ".npmrc",
    ".yarnrc.yml",
    ".pypirc",
    ".gem/credentials",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".gradle/gradle.properties",
    ".m2/settings.xml",
    ".terraform.d/credentials.tfrc.json",
    ".vault-token",
    ".password-store",
    ".local/share/keyrings",
    ".local/share/kwalletd",
    ".bash_history",
    ".zsh_history",
    ".zsh_sessions",
    ".python_history",
    ".node_repl_history",
    ".psql_history",
    ".claude",
    ".claude.json",
    ".codex",
    ".copilot",
    ".gemini",
    ".antigravity",
    ".cursor",
    ".mozilla",
    ".config/google-chrome",
    ".config/chromium",
    ".config/BraveSoftware",
    ".thunderbird",
    "Library/Keychains",
    "Library/Cookies",
    "Library/Mail",
    "Library/Messages",
    "Library/Safari",
    "Library/Calendars",
    "Library/Containers",
    "Library/Group Containers",
    "Library/Application Support",
    "Library/LaunchAgents",
    "Library/Mobile Documents",
    "AppData/Roaming",
    "AppData/Local/Google",
    "AppData/Local/Microsoft",
];

impl Keep {
    /// `own` is where Axiom keeps its state, sockets and binaries.
    pub fn new(home: Place, own: Vec<Place>) -> Self {
        let secret = SECRET.iter().filter_map(|s| home.join(s).ok()).collect();
        Self { home, own, secret }
    }

    pub fn with_secret(mut self, more: impl IntoIterator<Item = Place>) -> Self {
        self.secret.extend(more);
        self
    }

    /// What nobody reads.
    pub fn hidden(&self) -> impl Iterator<Item = &Place> {
        self.own.iter().chain(&self.secret)
    }

    pub fn hides(&self, p: &Place) -> bool {
        self.hidden().any(|h| h.covers_folded(p))
    }

    pub fn home(&self) -> &Place {
        &self.home
    }

    /// Why nobody may work in `root`, whatever else holds them back: it is too wide, or it holds or
    /// is inside what is kept from everybody (SI-12).
    pub fn refuses(&self, root: &Place) -> Option<BadProfile> {
        let either = |k: &Place| root.covers_folded(k) || k.covers_folded(root);
        if root.parent().is_none() || root.covers_folded(&self.home) {
            Some(BadProfile::TooWide(root.clone()))
        } else if self.own.iter().any(either) {
            Some(BadProfile::Own(root.clone()))
        } else if self.secret.iter().any(either) {
            Some(BadProfile::Secret(root.clone()))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadProfile {
    #[error("{0} is too much to write to")]
    TooWide(Place),
    #[error("{0} holds Axiom's own files")]
    Own(Place),
    #[error("{0} holds what signs you in, or is inside it")]
    Secret(Place),
    #[error("{0} is protected: {1}")]
    Protected(Place, &'static str),
    #[error("the agent may not start anything")]
    NoRun,
}

/// What one contained process may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    read: Reach,
    write: Reach,
    net: Net,
    hidden: Vec<Place>,
    /// Git folders written by a person's own act (decision 0018), in spite of their protected name:
    /// all but what git runs or is told by, which stays protected.
    vcs: Vec<Place>,
}

/// What stays protected inside a git folder that a person's commit writes: what git runs, what
/// configures it, what decides what it takes, and the same of submodules.
pub const VCS_KEPT: &[&str] =
    &["hooks", "config", "config.worktree", "info", "modules", "worktrees"];

impl Profile {
    /// `system` is read by every program: libraries, tools, certificates. `scratch` is this agent's
    /// own temporary folder.
    pub fn of(
        caps: &Caps,
        keep: &Keep,
        system: &Reach,
        scratch: &Place,
    ) -> Result<Self, BadProfile> {
        if !caps.run {
            return Err(BadProfile::NoRun);
        }
        for r in caps.write.roots() {
            let kept = keep.refuses(r);
            if let Some(e @ BadProfile::TooWide(_)) = kept {
                return Err(e);
            }
            if let Some(why) = paths::protected(r) {
                return Err(BadProfile::Protected(r.clone(), why));
            }
            if let Some(e) = kept {
                return Err(e);
            }
        }
        // A folder inside what is hidden cannot be shown: hiding wins, so say so at once.
        for r in caps.read.roots() {
            if let Some(h) = keep.own.iter().find(|h| h.covers_folded(r)) {
                return Err(BadProfile::Own(h.clone()));
            }
            if let Some(h) = keep.secret.iter().find(|h| h.covers_folded(r)) {
                return Err(BadProfile::Secret(h.clone()));
            }
        }
        let scratch = std::iter::once(scratch.clone());
        let write: Vec<Place> = caps.write.roots().iter().cloned().chain(scratch).collect();
        let read = caps.read.roots().iter().chain(system.roots()).chain(&write).cloned();
        Ok(Self {
            read: Reach::of(read),
            net: caps.net.clone(),
            hidden: keep.hidden().cloned().collect(),
            write: Reach::of(write),
            vcs: Vec::new(),
        })
    }

    /// For a person's own commit, branch or fast-forward (decision 0018), never for an agent: what
    /// `caps` reads, without a network, and `git_dir` written, the repository's own `.git`, but not
    /// what is kept in it ([`VCS_KEPT`]). With `folder`, the folder that holds it too, whose
    /// protected names stay protected.
    pub fn persons_git(
        caps: &Caps,
        keep: &Keep,
        system: &Reach,
        scratch: &Place,
        git_dir: &Place,
        folder: bool,
    ) -> Result<Self, BadProfile> {
        let parent = git_dir.parent().ok_or_else(|| BadProfile::TooWide(git_dir.clone()))?;
        if git_dir.name() != ".git" || !caps.read.covers(&parent) {
            return Err(BadProfile::TooWide(git_dir.clone()));
        }
        let write = if folder { Reach::of([parent]) } else { Reach::none() };
        let caps = Caps { write, net: Net::none(), ..caps.clone() };
        let mut p = Self::of(&caps, keep, system, scratch)?;
        if keep.hides(git_dir) {
            return Err(BadProfile::Secret(git_dir.clone()));
        }
        p.write = Reach::of(p.write.roots().iter().cloned().chain([git_dir.clone()]));
        p.vcs = vec![git_dir.clone()];
        Ok(p)
    }

    pub fn vcs(&self) -> &[Place] {
        &self.vcs
    }

    /// The same without writing (except the scratch folder) and without a network.
    pub fn read_only(
        caps: &Caps,
        keep: &Keep,
        system: &Reach,
        scratch: &Place,
    ) -> Result<Self, BadProfile> {
        let caps = Caps { write: Reach::none(), net: Net::none(), ..caps.clone() };
        Self::of(&caps, keep, system, scratch)
    }

    pub fn read(&self) -> &Reach {
        &self.read
    }
    pub fn write(&self) -> &Reach {
        &self.write
    }
    pub fn net(&self) -> &Net {
        &self.net
    }
    pub fn hidden(&self) -> &[Place] {
        &self.hidden
    }
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use crate::Tools;

    fn p(s: &str) -> Place {
        Place::new(s).unwrap()
    }
    fn keep() -> Keep {
        Keep::new(p("/h/me"), vec![p("/h/me/Library/Application Support/Axiom"), p("/opt/axiom")])
    }
    fn caps(read: &[&str], write: &[&str]) -> Caps {
        Caps {
            read: Reach::of(read.iter().map(|s| p(s))),
            write: Reach::of(write.iter().map(|s| p(s))),
            run: true,
            tools: Tools::All,
            ..Caps::default()
        }
    }
    fn of(c: &Caps) -> Result<Profile, BadProfile> {
        Profile::of(c, &keep(), &Reach::of([p("/usr")]), &p("/tmp/x"))
    }

    #[test]
    fn a_persons_commit_writes_the_git_folder_and_nothing_else() {
        let reads = caps(&["/h/me/w"], &[]);
        let git = p("/h/me/w/.git");
        let c = Profile::persons_git(
            &reads,
            &keep(),
            &Reach::of([p("/usr")]),
            &p("/tmp/x"),
            &git,
            false,
        )
        .unwrap();
        assert_eq!(c.vcs(), std::slice::from_ref(&git));
        assert!(c.write().covers(&p("/h/me/w/.git/objects")));
        assert!(!c.write().covers(&p("/h/me/w/a.rs")));
        assert!(c.net().is_empty());
        let m = Profile::persons_git(&reads, &keep(), &Reach::none(), &p("/tmp/x"), &git, true)
            .unwrap();
        assert!(m.write().covers(&p("/h/me/w/a.rs")));
        for bad in ["/h/me/w/.git/hooks", "/h/me/x/.git", "/h/me/w/.gitx", "/"] {
            let r =
                Profile::persons_git(&reads, &keep(), &Reach::none(), &p("/tmp/x"), &p(bad), false);
            assert!(r.is_err(), "{bad}");
        }
        assert!(
            Profile::of(&caps(&[], &["/h/me/w/.git"]), &keep(), &Reach::none(), &p("/tmp/x"))
                .is_err()
        );
    }

    #[test]
    fn what_is_never_written() {
        for (w, why) in [
            ("/", "TooWide"),
            ("/h", "TooWide"),
            ("/h/me", "TooWide"),
            ("/H/ME", "TooWide"),
            ("/opt", "Own"),
            ("/opt/axiom/bin", "Own"),
            ("/OPT/Axiom/x", "Own"),
            ("/h/me/.ssh", "Protected"),
            ("/h/me/w/.git/hooks", "Protected"),
            ("/h/me/Library", "Own"),
            ("/h/me/.config", "Secret"),
            ("/h/me/.kube/x", "Secret"),
        ] {
            let e = of(&caps(&[], &[w])).unwrap_err();
            assert!(format!("{e:?}").starts_with(why), "{w}: {e:?}");
        }
        assert!(of(&caps(&["/h/me/w"], &["/h/me/w"])).is_ok());
        assert!(matches!(of(&Caps { run: false, ..caps(&[], &[]) }), Err(BadProfile::NoRun)));
    }

    /// Where nobody works, whatever holds them back: also an agent that only reads, or a program
    /// that nothing holds back.
    #[test]
    fn where_nobody_works() {
        for (w, why) in [
            ("/", "TooWide"),
            ("/h", "TooWide"),
            ("/H/ME", "TooWide"),
            ("/opt/axiom/bin", "Own"),
            ("/h/me/Library/Application Support/Axiom", "Own"),
            ("/h/me/.kube/x", "Secret"),
        ] {
            let e = keep().refuses(&p(w));
            assert!(format!("{e:?}").starts_with(&format!("Some({why}")), "{w}: {e:?}");
        }
        for w in ["/h/me/w", "/h/me/w/.git", "/tmp/w"] {
            assert_eq!(keep().refuses(&p(w)), None, "{w}");
        }
    }

    #[test]
    fn what_is_never_read() {
        for r in [
            "/h/me/.ssh",
            "/h/me/.ssh/x",
            "/h/me/Library/Application Support/Axiom/d",
            "/h/me/.SSH/x",
        ] {
            assert!(of(&caps(&[r], &[])).is_err(), "{r}");
        }
        // A wider folder may be read; what is hidden in it stays hidden.
        let f = of(&caps(&["/h/me"], &[])).unwrap();
        assert!(f.hidden().contains(&p("/h/me/.ssh")));
        assert!(keep().hides(&p("/h/me/.ssh/id_ed25519")) && keep().hides(&p("/h/me/.Aws")));
        assert!(!keep().hides(&p("/h/me/w")));
    }

    #[test]
    fn nothing_asked_for_is_nothing_but_the_scratch_folder() {
        let f = of(&caps(&[], &[])).unwrap();
        assert_eq!(f.write().roots(), [p("/tmp/x")]);
        assert_eq!(f.read().roots(), [p("/tmp/x"), p("/usr")]);
        assert!(f.net().is_empty());
        let all =
            Caps { net: Net::of([crate::Host::parse("a.io").unwrap()]), ..caps(&["/w"], &["/w"]) };
        let r = Profile::read_only(&all, &keep(), &Reach::of([p("/usr")]), &p("/tmp/x")).unwrap();
        assert_eq!(r.write().roots(), [p("/tmp/x")]);
        assert!(r.net().is_empty() && r.read().covers(&p("/w/a")));
    }
}
