//! What the host does in a folder for agents and their people: finds and reads files, walks and
//! searches it, copies it for an agent that works apart, and an agent's browser. Until decision 0023
//! this was also the tools of Axiom's own loop, each planned, judged and then done exactly so; those
//! went with the loop.

use std::path::PathBuf;

use axiom_policy::{Access, Action, Caps, Decision, Keep, Place, Policy, Reach, Verdict};
use axiom_proto::AgentId;
use serde_json::{Value, json};

pub mod browse;
pub mod copy;
pub mod fs;
pub mod text;
pub mod walk;

/// Where an agent works and what it may. From the session's record, never from the model (SI-10).
/// Every place in it is real: without links.
#[derive(Debug, Clone)]
pub struct Site {
    pub workspace: Place,
    pub caps: Caps,
    pub keep: Keep,
    pub access: Access,
    pub policy: Policy,
    /// What every program reads.
    pub system: Reach,
    /// This agent's own temporary folder.
    pub scratch: Place,
    /// Where programs are found.
    pub path: Vec<Place>,
    pub chain: Vec<AgentId>,
}

impl Site {
    fn program(&self, name: &str) -> Option<Place> {
        if name.contains('/') {
            return None;
        }
        self.path.iter().filter_map(|d| d.join(name).ok()).find(|p| p.as_path().is_file())
    }

    /// Whether an agent here reads it without a question.
    pub fn reads(&self, p: &Place) -> bool {
        self.judge(Action::Read(p)).decision == Decision::Allow
    }

    fn judge(&self, a: Action<'_>) -> Verdict {
        self.policy
            .decide(a, self.access, &self.caps, &self.keep, &self.workspace, &|n| self.program(n))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

/// What identifies a tool's meaning: any change of it is another tool (SI-19).
pub fn schema_digest(s: &Spec) -> String {
    let all = json!([s.name, s.description, s.schema]);
    fs::digest(all.to_string().as_bytes())
}

/// What came of a call of one of Axiom's tools, for the agent that called it.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub ok: bool,
    /// For the agent.
    pub text: String,
    /// For the person, after what was shown as it came; `None`: what the agent gets.
    pub rest: Option<String>,
    /// For the person.
    pub detail: Value,
}

impl Output {
    #[cfg_attr(not(unix), allow(dead_code))]
    fn ok(text: String) -> Self {
        Self { ok: true, text, rest: None, detail: Value::Null }
    }
    fn bad(text: impl ToString) -> Self {
        Self { ok: false, text: text.to_string(), rest: None, detail: Value::Null }
    }
}

/// Many agents send `null` for what they leave out, and whole numbers as `1.0`.
pub(crate) fn args<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, String> {
    let mut v = v.clone();
    if let Some(all) = v.as_object_mut() {
        all.retain(|_, x| !x.is_null());
        for x in all.values_mut() {
            if let Some(f) = x.as_f64().filter(|f| x.is_f64() && f.fract() == 0.0)
                && (0.0..1e15).contains(&f)
            {
                *x = json!(f as u64);
            }
        }
    }
    T::deserialize(v).map_err(|e| format!("the arguments cannot be used: {e}"))
}

/// The folders programs are found in and what every program reads, as far as they exist here.
pub fn system(home: &Place) -> (Vec<Place>, Reach) {
    let path = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"];
    let read = [
        "/bin",
        "/sbin",
        "/usr",
        "/lib",
        "/lib32",
        "/lib64",
        "/opt",
        "/nix/store",
        "/System",
        "/Library/Apple",
        "/Library/Developer",
        "/Library/Frameworks",
        "/Library/Preferences/com.apple.dt.Xcode.plist",
        "/private/var/select",
        "/private/var/db/timezone",
        "/private/etc/localtime",
        "/private/etc/passwd",
        "/private/etc/ssl",
        "/private/etc/zshenv",
        "/private/etc/hosts",
        "/private/etc/protocols",
        "/private/etc/services",
        "/etc/alternatives",
        "/etc/ld.so.cache",
        "/etc/ld.so.conf",
        "/etc/ld.so.conf.d",
        "/etc/passwd",
        "/etc/group",
        "/etc/nsswitch.conf",
        "/etc/ssl",
        "/etc/ca-certificates",
        "/etc/localtime",
        "/etc/pki",
    ];
    // Tools a person installed for themself; what signs them in there stays hidden.
    let own = [
        ".cargo",
        ".rustup",
        ".local/bin",
        ".nvm",
        ".volta",
        ".pyenv",
        ".rbenv",
        ".bun",
        ".deno",
        "go",
        ".sdkman",
        "fvm",
    ];
    let real = |p: PathBuf| std::fs::canonicalize(p).ok().and_then(|p| Place::new(p).ok());
    let home_at = |s: &str| home.as_path().join(s);
    let bins = [".cargo/bin", ".local/bin", ".bun/bin", ".deno/bin", "go/bin", ".volta/bin"];
    let path = bins
        .iter()
        .map(|b| home_at(b))
        .chain(path.iter().map(PathBuf::from))
        .filter_map(real)
        .collect();
    let read =
        read.iter().map(PathBuf::from).chain(own.iter().map(|o| home_at(o))).filter_map(real);
    (path, Reach::of(read))
}
