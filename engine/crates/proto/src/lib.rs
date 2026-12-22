//! The wire between Axiom's host and its clients (docs/protocol/wire.md).
//!
//! One JSON object per line. A reader ignores fields it does not know; an event body it does not
//! know decodes as [`Body::Unknown`], so an older client keeps its place in the sequence.

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod arranged;
mod attachments;
mod awake;
mod filled;
pub mod git;
mod gone;
mod import;
pub mod limits;
mod prompts;
mod pulls;
pub mod questions;
mod quota;
mod report;
mod schedules;
pub mod script;
mod search;
pub mod terminal;
mod told;
mod usage;

pub use attachments::{
    ATTACH_PART, ATTACHED_NOTE, Attached, AttachedKind, AttachedPart, MOST_ATTACHED,
};
pub use awake::{Awake, Held, StayAwake};
pub use filled::{Filled, PROMPT};
pub use gone::{DELETED, Deleted, OnlyIn};
pub use import::*;
pub use prompts::{Hears, Moment};
pub use pulls::{CheckState, Pull, PullCheck, PullComment, PullLook, PullOpened, PullState};
pub use quota::{AccountLimits, LimitStop, PlanWindow, WindowKind};
pub use report::{JournalStand, Logged, Report, Runner};
pub use schedules::*;
pub use search::{FoundSaid, FoundSession, MOST_HITS, SEARCH_WORDS, SNIPPET, Searched};
pub use told::{Continued, Why};
pub use usage::{USAGE_COSTS, USAGE_ROWS, UsageBy, UsageCost, UsageRow, UsageSum};

pub use questions::{Ask, AskOption, Pick};

pub use arranged::*;

/// Raised when a change would be misread by the other side.
pub const PROTOCOL: u32 = 1;

/// A longer line is an error, not a buffer.
pub const MAX_LINE: usize = 8 * 1024 * 1024;

/// Most sessions in one answer.
pub const MAX_LIST: u32 = 1000;

macro_rules! ids {
    ($($(#[$m:meta])* $name:ident $prefix:literal),* $(,)?) => {$(
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);
        impl $name {
            pub fn new() -> Self {
                Self(fresh($prefix))
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    )*};
}
ids!(SessionId "s", AgentId "a", RunId "r", ItemId "i", RequestId "q", QuestionId "w");

/// Sortable by creation time: milliseconds, then 64 random bits.
fn fresh(prefix: &str) -> String {
    let mut b = [0u8; 8];
    // A failing system generator leaves zeroes; the time and a counter still keep ids distinct.
    let _ = getrandom::fill(&mut b);
    static N: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{prefix}_{:011x}{:016x}{n:04x}", now_ms(), u64::from_le_bytes(b))
}

/// Fills `b` from the system's generator, or says why it cannot.
pub fn random(b: &mut [u8]) -> Result<(), String> {
    getrandom::fill(b).map_err(|e| e.to_string())
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// How a run reaches intelligence: five separate things (docs/architecture/overview.md).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Execution {
    pub harness: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// How fast, where that can be told. It has a price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<String>,
}

/// What an agent may do without asking (`axiom-policy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Read,
    Ask,
    Work,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Waiting,
    Running,
    Asking,
    Paused,
    Done,
    Failed,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Completed,
    Failed,
    /// Stopped by a person.
    Cancelled,
    /// The host or the machine went away while it ran.
    Interrupted,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    /// What a person or another agent said to this agent.
    Prompt,
    Prose,
    Reasoning,
    Tool,
    Notice,
    /// A plan an agent of Axiom's own loop handed in, for its person to accept: Markdown. Only in
    /// sessions of before decision 0023.
    Plan,
    #[serde(other)]
    Unknown,
}

/// How a number is known. A client never shows one without this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    Reported,
    Measured,
    Estimated,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
    /// Share of the context window in use, 0–1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<f64>,
    /// The whole prompt, where that is told: with what was read from a cache and written to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<u64>,
    /// Of `cache_write`, what was written to be kept for an hour, which costs more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_long: Option<u64>,
}

/// What a figure is the sum of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Covers {
    /// One answer of a model.
    Answer,
    /// From a prompt to the end of what came of it.
    Turn,
    /// Everything so far, as whoever runs the loop counts it: a running total, not to be added up.
    Session,
    /// Not said.
    #[default]
    #[serde(other)]
    Unknown,
}
impl Covers {
    fn unknown(&self) -> bool {
        *self == Self::Unknown
    }
}

/// Who is paid, and how.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    /// By use.
    Key,
    /// A plan: a cost is what it would have been by use. Of a plan signed in to here, only in
    /// sessions of before decision 0023.
    Plan,
    /// A program of the person's own, which signs in by itself. Which way is its own.
    Program,
    /// Nobody: a server that takes no key.
    Open,
    #[default]
    #[serde(other)]
    Unknown,
}

/// What was used, as it was then: accounts are removed, and agents run on something else.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsedOn {
    pub harness: String,
    #[serde(default)]
    pub lane: Lane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// The one that was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The one that is said to have answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered: Option<String>,
    /// How fast it is said to have been done, where that has a price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cost {
    pub amount: f64,
    /// ISO 4217, or what a provider calls its own.
    pub currency: String,
    pub provenance: Provenance,
    #[serde(default, skip_serializing_if = "Covers::unknown")]
    pub of: Covers,
}

/// One model's part of everything so far, or all of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelTotal {
    /// Absent: of all models together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub usage: Usage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<Cost>,
}

/// One of the things an agent means to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Todo {
    pub text: String,
    pub state: TodoState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoState {
    Todo,
    Doing,
    Done,
    #[serde(other)]
    Unknown,
}

fn fifty() -> u32 {
    50
}

fn not(b: &bool) -> bool {
    !*b
}

/// Where a branch of Axiom's own loop began (decision 0015, which 0023 reversed): in sessions of
/// before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branched {
    pub agent: AgentId,
    pub item: ItemId,
    /// The item is the last of it; otherwise it is the first that is not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with: bool,
}

fn none(n: &u64) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Body {
    #[serde(rename = "session.created")]
    SessionCreated {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
    },
    #[serde(rename = "session.titled")]
    SessionTitled {
        title: String,
        /// It is a person's own; absent: it was named by itself.
        #[serde(default, skip_serializing_if = "not")]
        person: bool,
    },
    #[serde(rename = "agent.added")]
    AgentAdded {
        agent: AgentId,
        name: String,
        execution: Box<Execution>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<AgentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<Access>,
        /// It works in a copy of the folder of its own.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        apart: bool,
        /// It goes on from another's conversation, whose items are its own up to there. Of an agent of
        /// Axiom's own loop, in sessions of before decision 0023.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<Box<Branched>>,
        /// It only reads, and hands in a plan. As `from`.
        #[serde(default, skip_serializing_if = "not")]
        plan: bool,
    },
    /// What it runs on or may do is another from here on.
    #[serde(rename = "agent.changed")]
    AgentChanged {
        agent: AgentId,
        execution: Box<Execution>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<Access>,
        /// As [`Body::AgentAdded`].
        #[serde(default, skip_serializing_if = "not")]
        plan: bool,
    },
    #[serde(rename = "agent.state")]
    AgentState { agent: AgentId, state: AgentState },
    #[serde(rename = "run.started")]
    RunStarted {
        run: RunId,
        agent: AgentId,
        /// Absent: something was said to it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<Why>,
    },
    /// Its person has asked for it to stop, and it is told so next. Recovery ends such a run as
    /// stopped, not as cut short.
    #[serde(rename = "run.stopping")]
    RunStopping { run: RunId },
    #[serde(rename = "run.ended")]
    RunEnded {
        run: RunId,
        outcome: Outcome,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        /// It failed because what it runs on is spent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<Box<LimitStop>>,
    },
    #[serde(rename = "item.started")]
    ItemStarted {
        item: ItemId,
        run: RunId,
        agent: AgentId,
        kind: ItemKind,
        /// For a tool: its name. Otherwise empty.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        name: String,
        /// For a tool: its arguments, as the model wrote them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Value>,
        /// How long they were, if they were too long to keep: then `args` is absent.
        #[serde(default, skip_serializing_if = "none")]
        args_cut: u64,
        /// Of what a person said: the name their client gave it ([`Call::Prompt`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// Of what a person said: what they gave with it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        with: Vec<Attached>,
    },
    /// Text appended to an item. Coalesced: one per item per flush.
    #[serde(rename = "item.delta")]
    ItemDelta { item: ItemId, text: String },
    /// Authoritative: `text` replaces every delta before it.
    #[serde(rename = "item.ended")]
    ItemEnded {
        item: ItemId,
        outcome: Outcome,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        /// As `args_cut`.
        #[serde(default, skip_serializing_if = "none")]
        result_cut: u64,
    },
    #[serde(rename = "request.opened")]
    RequestOpened {
        request: RequestId,
        agent: AgentId,
        what: String,
        subject: String,
        scope: String,
        /// Whether an answer can still reach the asker.
        answerable: Answerable,
        /// Names exactly this question. Sent back with the answer, so that what was shown is what is
        /// answered (SI-2).
        #[serde(default, skip_serializing_if = "String::is_empty")]
        digest: String,
        /// The tool call it is about.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item: Option<ItemId>,
        /// Whether it can be allowed for the rest of the session.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        session: bool,
    },
    #[serde(rename = "request.closed")]
    RequestClosed { request: RequestId, answer: String },
    /// An agent asks its person something: no approval (SI-2), and nothing is allowed by an answer.
    #[serde(rename = "question.opened")]
    QuestionOpened {
        question: QuestionId,
        agent: AgentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<RunId>,
        asks: Vec<Ask>,
        /// Names exactly these. Sent back with the answer.
        digest: String,
    },
    #[serde(rename = "question.closed")]
    QuestionClosed {
        question: QuestionId,
        how: questions::Closed,
        /// What it was answered; of one that expired, what was said too late to be heard.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        said: Vec<Pick>,
    },
    #[serde(rename = "usage")]
    Usage {
        agent: AgentId,
        usage: Usage,
        provenance: Provenance,
        /// What `usage` covers.
        #[serde(default, skip_serializing_if = "Covers::unknown")]
        of: Covers,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<RunId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<Box<UsedOn>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost: Option<Box<Cost>>,
        /// By model, where that is told.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        totals: Vec<ModelTotal>,
        /// The answer broke off or was stopped: there may have been more than was told by then.
        #[serde(default, skip_serializing_if = "not")]
        cut: bool,
        /// Not for the conversation itself, but to summarise it: room made in the conversation of an
        /// agent of Axiom's own loop, in sessions of before decision 0023.
        #[serde(default, skip_serializing_if = "not")]
        aside: bool,
    },
    /// How full an agent's context is, in tokens, in place of what was said before. Nothing to add up.
    #[serde(rename = "agent.context")]
    AgentContext {
        agent: AgentId,
        /// Absent: not known any more, as after it was shortened.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        used: Option<u64>,
        /// How many there may be, once that is known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<u64>,
        provenance: Provenance,
    },
    /// What an agent means to do, as it says itself: all of it, in place of what it said before.
    /// Without steps and text there is none any more.
    #[serde(rename = "todo")]
    Todo {
        agent: AgentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<RunId>,
        #[serde(default)]
        steps: Vec<Todo>,
        /// Markdown.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// Where the beginning of the session is from (decision 0026).
    #[serde(rename = "session.brought")]
    SessionBrought(Box<BroughtIn>),
    /// Something said to an agent waits to be heard by it. Said again if it changes.
    #[serde(rename = "prompt.waits")]
    PromptWaits {
        agent: AgentId,
        item: ItemId,
        /// Until the turn it is in is over ([`Moment::After`]).
        #[serde(default, skip_serializing_if = "not")]
        after: bool,
    },
    /// It is told these now: they wait no longer.
    #[serde(rename = "prompt.heard")]
    PromptHeard { agent: AgentId, items: Vec<ItemId> },
    /// A person has taken it back, and the agent has heard nothing of it.
    #[serde(rename = "prompt.taken")]
    PromptTaken { agent: AgentId, item: ItemId },
    /// What an agent's program does with what is said to it while it works, as it has said itself.
    #[serde(rename = "agent.hears")]
    AgentHears { agent: AgentId, how: Hears },
    /// Something newer than this build.
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answerable {
    /// The asker is waiting in this process.
    Live,
    /// The answer will be delivered as a message when the agent next runs.
    Message,
    /// The asker is gone; the request is history.
    No,
    #[serde(other)]
    Unknown,
}

/// One entry of a session's journal. `seq` starts at 1 and rises by one as events happen. Stored
/// history may have holes: the deltas of an ended item are folded into its `item.ended`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub at: u64,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: SessionId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    pub created: u64,
    pub updated: u64,
    pub last_seq: u64,
    pub running: bool,
    #[serde(flatten)]
    pub arranged: Arranged,
}

/// What it is that waits for a person.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    /// A question that is open: may it do something.
    #[default]
    Asks,
    /// It wants to know something, and allows nothing by it: `question`.
    Question,
    /// Its run failed, and nobody has seen that.
    Failed,
    /// What it runs on is spent.
    Limit,
    /// It has finished, and nobody has seen that.
    Finished,
    /// The host ended while it worked.
    Cut,
    #[serde(other)]
    Unknown,
}

/// Something that waits for a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waits {
    #[serde(default)]
    pub need: Need,
    pub session: SessionId,
    pub title: String,
    pub agent: AgentId,
    pub name: String,
    /// Of a question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<RequestId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<QuestionId>,
    /// Of what was cut short: what [`Call::Continue`] names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunId>,
    #[serde(default)]
    pub what: String,
    /// The beginning of what it is about. All of it is where it is asked, and is answered there.
    pub subject: String,
    /// Since when.
    pub at: u64,
    /// Of a limit: when it resets, in milliseconds since 1970, if that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    /// The person has put its session off, and is not to be asked now.
    #[serde(default, skip_serializing_if = "not")]
    pub snoozed: bool,
}

/// What has been changed in a folder since its last commit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    /// Git has something to do with the folder. If not, nothing else is known.
    pub repository: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub files: Vec<Changed>,
    /// A unified diff of them, without prefixes.
    pub diff: String,
    /// All of it is here.
    pub whole: bool,
    /// The repositories in the folder: `""` is the folder's own, others are paths below it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<String>,
    /// Which of them this is of: the one that was asked for, or that was taken where none was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    /// The branch it follows, and how far it is ahead and behind as git knew at the last fetch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<u32>,
    /// What it is compared with, if not the last commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub against: Option<String>,
    /// The branch that is the repository's own (its remote's `HEAD`, or `main` or `master`): a
    /// commit to it is asked about once more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_branch: Option<String>,
    /// The repository has hooks, which a commit or push from Axiom does not run (decision 0018).
    #[serde(default, skip_serializing_if = "not")]
    pub hooks: bool,
    /// The remote a push or a pull talks to, and its address, as the repository says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_url: Option<String>,
}

/// Who commits, where the person's own git does not say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
    pub name: String,
    pub email: String,
}

/// What a commit came to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Committed {
    pub commit: CommitInfo,
    /// On a branch made for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Hooks the repository has were not run.
    #[serde(default, skip_serializing_if = "not")]
    pub hooks: bool,
    /// The person's git would have signed it; it is not signed.
    #[serde(default, skip_serializing_if = "not")]
    pub unsigned: bool,
    /// Files that changed while git read them: what was committed is what git read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
}

/// The model that writes short texts (decision 0023): of an account with a key, or of a server on
/// this computer, never of a plan. What it is sent goes there (PR-2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextsModel {
    pub connection: String,
    /// The account's, as its person named it.
    pub name: String,
    pub provider: String,
    /// Of a server of the person's own; a provider's own otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub model: String,
}

/// A commit message that the model for short texts wrote for what a person chose (W-43). Nothing
/// was committed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggested {
    pub message: String,
    /// Where the diff and the subjects were sent.
    pub to: TextsModel,
    /// All of the diff of what was sent; false: it was cut at the host's limit.
    pub whole: bool,
    /// Files that were chosen and not sent, each with why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<NotSent>,
}

/// A file that was not sent anywhere, and why.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotSent {
    pub path: String,
    pub why: String,
}

/// A commit, as the log says it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitInfo {
    pub id: String,
    pub author: String,
    /// Seconds since 1970.
    pub at: u64,
    pub subject: String,
}

/// One commit: what it says and what it changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitShown {
    pub commit: CommitInfo,
    pub message: String,
    /// A unified diff, without prefixes.
    pub diff: String,
    pub whole: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub path: String,
    /// `new`, `changed`, `removed` or `conflict`.
    pub what: String,
    /// Of what is there now, as `copy.bring` and `git.commit` have it; absent if there is none, or
    /// it is too large to be committed from here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// Why what is in it is given to no model: it is protected, or kept from agents. A person sees it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<String>,
}

/// What an agent has changed in its own copy of the folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyChanges {
    /// There is one: it has been spoken to.
    pub made: bool,
    pub files: Vec<CopyFile>,
    /// These are all.
    pub whole: bool,
    /// What git ignores and only the copy has: files, or folders of them.
    #[serde(default)]
    pub ignored: usize,
    /// What was not copied or is not told of: it has no name that can be written down, is too deep,
    /// or is no plain file.
    #[serde(default)]
    pub odd: usize,
    /// The last that was brought in, if it can be put back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<CopyBack>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyBack {
    pub id: String,
    pub files: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyFile {
    pub path: String,
    /// `new`, `changed` or `removed`.
    pub what: String,
    /// What the copy has now; absent if it was removed there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// It can be run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub run: bool,
    /// What the folder has now; absent if it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub there: Option<String>,
    /// What bringing it in would do to the folder; absent if that cannot be shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    /// The folder's own has changed too: it is not brought in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clash: bool,
    /// The folder's own had changed too when the copy was brought up to date, and the agent has not
    /// touched its own since.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsettled: bool,
    /// Why it is never brought in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub never: Option<String>,
    /// Why what is in it is given to no other model, as of what has changed in the folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<String>,
    /// It runs when someone builds, tests or installs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs: bool,
    /// Other agents that have changed it in their own copies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
}

/// A change, as a person has seen it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopySeen {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub run: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub there: Option<String>,
}

/// A file of a folder, for a person to read. Nothing of it is followed or run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileText {
    /// Below the folder, with `/` between names.
    pub path: String,
    pub size: u64,
    /// Of all its bytes, as `copy.bring` has them.
    pub digest: String,
    /// `text`, `image` or `other`.
    pub kind: String,
    /// Of text, as far as it is sent; what is not UTF-8 is replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Of an image: what kind (`png`, `jpeg`, `gif`, `webp`, `bmp`), and its bytes in base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<String>,
    /// All of it is here.
    pub whole: bool,
}

/// What is in a folder of a folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileList {
    pub path: String,
    pub entries: Vec<FileEntry>,
    /// Left out: what git ignores, or what is kept from agents.
    #[serde(default)]
    pub hidden: usize,
    /// These are all.
    pub whole: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folder: bool,
}

/// Lines found in a folder's files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// In how many files.
    pub files: usize,
    /// Not searched: too large or not text.
    #[serde(default)]
    pub unread: usize,
    /// All were looked through, and all that fit are here.
    pub whole: bool,
    /// Why it ended before that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub path: String,
    /// From 1.
    pub line: u32,
    /// The line, cut at 300 characters.
    pub text: String,
}

/// What an agent's program runs. (Until decision 0023: a command one of Axiom's own agents left
/// running.)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobInfo {
    pub session: SessionId,
    pub agent: AgentId,
    pub job: u32,
    pub command: String,
    /// Seconds since it began.
    pub age: u64,
    /// How it ended; absent while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    /// What it said last, at most 4 KiB, without what a terminal would do with it.
    pub last: String,
    /// What it runs now, the first one first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub processes: Vec<ProcessInfo>,
}

/// One process of what an agent runs, as the system says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    /// Processor time it has used, in all.
    pub cpu_ms: u64,
    /// Memory it holds now, bytes.
    pub memory: u64,
    /// Its parent has ended: it was left behind, and ends with the job all the same.
    #[serde(default, skip_serializing_if = "not")]
    pub orphan: bool,
    /// The ports it listens on, on this computer's loopback address: a server (decision 0021).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<u16>,
}

/// An editor of the person's own that was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorInfo {
    pub id: String,
    pub name: String,
    pub path: String,
}

/// A folder sessions are begun in, as its person has named and set it up. Kept by Axiom, never read
/// from the folder (SI-5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderInfo {
    pub id: String,
    /// Real, without links.
    pub path: String,
    /// What the person calls it; absent: the last part of its path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "not")]
    pub pinned: bool,
    /// What a new session there begins with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<Execution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
    /// What runs there by a key: dev, test, build.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<FolderCommand>,
    /// Another folder is at its path now than when it was set up: nothing of it is used until its
    /// person says so again.
    #[serde(default, skip_serializing_if = "not")]
    pub moved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderCommand {
    pub name: String,
    /// As a shell has it, whole.
    pub command: String,
    /// One of the client's icons, by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// 1 to 9: with the keys of the window it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<u8>,
}

/// An agent's browser (decision 0021): one page, of what its jobs serve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserInfo {
    pub session: SessionId,
    pub agent: AgentId,
    pub url: String,
    pub title: String,
    /// Its person holds it: the agent waits.
    #[serde(default, skip_serializing_if = "not")]
    pub person: bool,
}

/// What a person is shown of an agent's browser: a picture, never the page itself (SI-14).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BrowserView {
    pub version: u64,
    /// JPEG, in base64; absent until there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<String>,
    pub width: u32,
    pub height: u32,
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "not")]
    pub person: bool,
    #[serde(default, skip_serializing_if = "not")]
    pub dark: bool,
    #[serde(default, skip_serializing_if = "not")]
    pub loading: bool,
    /// What the page asked for and was refused, last first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
}

/// What a person does on the page while they hold it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserInput {
    /// `event`: pressed, released, moved. `button`: left, middle, right, none.
    Mouse {
        event: String,
        x: f64,
        y: f64,
        button: String,
        #[serde(default)]
        clicks: u32,
        #[serde(default)]
        modifiers: u32,
    },
    Wheel {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    /// `event`: down, up; `key` and `code` as the DOM names them.
    Key {
        event: String,
        key: String,
        code: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        modifiers: u32,
    },
    Text {
        text: String,
    },
}

/// What a person pointed at on an agent's page, for their draft (W-51). All of it is the page's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pointed {
    pub selector: String,
    pub text: String,
    pub styles: Vec<(String, String)>,
    /// Left, top, width, height, in the page's pixels.
    pub rect: [f64; 4],
    /// PNG, in base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    pub url: String,
}

/// A person's own terminal (decision 0022).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalInfo {
    pub terminal: String,
    pub session: SessionId,
    /// What it is called: what a program in it said, or what runs in it.
    pub title: String,
    /// Something other than its shell runs in front.
    #[serde(default, skip_serializing_if = "not")]
    pub busy: bool,
    /// How it ended; absent while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
}

/// What a terminal shows, as its emulator in the host keeps it: text and colours, nothing a program
/// wrote as such (T42).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub terminal: String,
    /// Higher each time it changes.
    pub version: u64,
    pub cols: u16,
    pub rows: Vec<Vec<Span>>,
    /// Row and column, from 0; absent while it is hidden or scrolled away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<(u16, u16)>,
    pub title: String,
    /// Lines scrolled back from the end, and how many there are to scroll back through.
    #[serde(default)]
    pub back: u32,
    #[serde(default)]
    pub most_back: u32,
    /// The program in it wants arrow keys as an application does, and pasted text marked.
    #[serde(default, skip_serializing_if = "not")]
    pub app_cursor: bool,
    #[serde(default, skip_serializing_if = "not")]
    pub bracketed: bool,
    /// A program has the whole screen, and there is nothing to scroll back through.
    #[serde(default, skip_serializing_if = "not")]
    pub alternate: bool,
    /// What the program wants to be told of the mouse, and whether in the form that has no limit of
    /// columns (SGR).
    #[serde(default, skip_serializing_if = "terminal::Mouse::none")]
    pub mouse: terminal::Mouse,
    #[serde(default, skip_serializing_if = "not")]
    pub sgr: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
}

/// Text of one look.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    /// `0`..`255`, or `#rrggbb`; absent: the terminal's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    /// Bold 1, dim 2, italic 4, underlined 8, inverse 16.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub style: u8,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// A harness, as it was found without being run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessInfo {
    pub id: String,
    pub name: String,
    /// The program, if it is there and may be started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// It cannot be told to ignore a folder's own settings for it.
    pub needs_trust: bool,
    /// Nor where it runs the model of an account, as Axiom sets it up for that.
    #[serde(default)]
    pub accounts_need_trust: bool,
    /// What it has a mode for.
    pub access: Vec<Access>,
    /// It can be told how hard to try (`low`, `medium`, `high`).
    #[serde(default)]
    pub effort: bool,
    /// It may say how much of its account's plan is used, while it runs.
    #[serde(default, skip_serializing_if = "not")]
    pub tells_limits: bool,
    /// What an account of it beside the first is called as a provider, if there can be any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<String>,
    /// The person added it themself.
    #[serde(default, skip_serializing_if = "not")]
    pub own: bool,
    /// The providers whose accounts of Axiom's it can run the models of (decision 0023); none: it
    /// runs only its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<String>,
    /// It is the one that runs them now.
    #[serde(default, skip_serializing_if = "not")]
    pub chosen: bool,
    /// Where it is not there: what its own documentation has a person type to install it, at the
    /// version Axiom names. Axiom runs nothing of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<String>,
    /// It can ask its person something, with Axiom's tool or its own, whatever its access.
    #[serde(default, skip_serializing_if = "not")]
    pub asks: bool,
}

/// How a program is started, as its person has said it, of it or of one account of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramInfo {
    /// [`HarnessInfo::id`].
    pub harness: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Of one the person added themself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Absent: it is looked for by its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub vars: Vec<VarInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VarInfo {
    pub name: String,
    /// Absent: it is a secret, and not shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Whether it is there when the host has been restarted.
    #[serde(default)]
    pub lasts: bool,
}

/// A variable a program is to be given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VarSet {
    pub name: String,
    /// Absent: the secret that is there stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<SecretText>,
    /// It goes to the system's store. One whose name says that it is a secret does in any case.
    #[serde(default)]
    pub secret: bool,
}

/// A limit the host keeps, in words for a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    /// What it is a limit of; those of one kind come together.
    pub of: String,
    pub what: String,
    /// Absent: there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<u64>,
    pub unit: Unit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Count,
    Bytes,
    Seconds,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum Call {
    /// Must be the first line on a connection.
    #[serde(rename = "hello")]
    Hello { token: String, client: String, protocol: u32 },
    /// Instead of `hello`, from a program an agent is: opens `peer.call` for it and nothing else.
    #[serde(rename = "peer.hello")]
    PeerHello { grant: String },
    /// A call of one of the tools its answer named.
    #[serde(rename = "peer.call")]
    Peer { tool: String, args: serde_json::Value },
    #[serde(rename = "host.status")]
    Status {},
    /// The limits this host keeps: an array of [`Limit`].
    #[serde(rename = "host.limits")]
    Limits {},
    /// Stops the host if nothing runs, or always with `force`.
    #[serde(rename = "host.shutdown")]
    Shutdown {
        #[serde(default)]
        force: bool,
    },
    /// Newest first. A list shorter than `limit` is the last.
    #[serde(rename = "session.list")]
    SessionList {
        /// At most [`MAX_LIST`].
        #[serde(default = "two_hundred")]
        limit: u32,
        #[serde(default)]
        offset: u32,
    },
    #[serde(rename = "session.create")]
    SessionCreate {
        title: String,
        #[serde(default)]
        workspace: Option<String>,
    },
    /// Looks for words in all sessions: what they are called, and what was said in them. At most
    /// `limit` of each, [`MOST_HITS`] if nothing is said. Answers with [`Searched`].
    #[serde(rename = "session.search")]
    SessionSearch {
        words: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// Names a session, from 1 to [`limits::TITLE`] bytes; with no words, it has the name again that
    /// it was made with.
    #[serde(rename = "session.title")]
    SessionTitle { session: SessionId, title: String },
    /// Deletes a session that is called `title`, with all that was said in it and what its agents
    /// had. Refused, and nothing changed, while something runs in it, unless `stop`, and while a copy
    /// has what is nowhere else, unless `lose`. Answers with [`Deleted`].
    #[serde(rename = "session.delete")]
    SessionDelete {
        session: SessionId,
        title: String,
        #[serde(default, skip_serializing_if = "not")]
        stop: bool,
        #[serde(default, skip_serializing_if = "not")]
        lose: bool,
    },
    /// Arranges a person's sessions: all of `sessions`, from 1 to [`MOST_ARRANGED`], or none.
    /// Answers with an array of [`Before`], for `restore`.
    #[serde(rename = "session.arrange")]
    SessionArrange {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sessions: Vec<SessionId>,
        act: Arrange,
    },
    /// After how many days without a word a session is set aside by itself: an [`AsideRule`].
    #[serde(rename = "session.rule")]
    SessionRule {},
    /// Says it; without `days`, none is. Begins at once.
    #[serde(rename = "session.rule.set")]
    SessionRuleSet {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        days: Option<u32>,
    },
    /// Sends the events after `after`, then follows.
    #[serde(rename = "session.follow")]
    Follow {
        session: SessionId,
        #[serde(default)]
        after: u64,
    },
    #[serde(rename = "session.unfollow")]
    Unfollow { session: SessionId },
    /// Plays a recorded script as an agent of the session. The agent's harness is `replay`.
    #[serde(rename = "replay.start")]
    ReplayStart {
        session: SessionId,
        path: String,
        /// 1 = as recorded; 0 = as fast as possible.
        #[serde(default = "one")]
        speed: f64,
    },
    #[serde(rename = "run.cancel")]
    Cancel { session: SessionId, run: RunId },
    /// Adds an agent to a session that has a workspace. Answers with its id.
    #[serde(rename = "agent.add")]
    AgentAdd {
        session: SessionId,
        name: String,
        /// A harness this host knows ([`HarnessInfo`]). One that runs accounts' models is given one
        /// with `connection` and `model`; with no harness, that is the one chosen for it
        /// (`harness.choose`). Another is a program of the person's own that signs in by itself: its
        /// connection, if it has one, is another account of that program. Axiom runs no model
        /// itself (decision 0023): `axiom` is refused.
        execution: Execution,
        access: Access,
        /// The folder's own settings for such a program may take effect (SI-5).
        #[serde(default)]
        trust: bool,
        /// It works in a copy of the folder, made when it is first spoken to; what it changes there
        /// gets into the folder by `copy.bring` only.
        #[serde(default)]
        apart: bool,
    },
    /// What has been changed in a session's folder since its last commit, or since `against` (a
    /// branch or a commit; with `base`, since where it and the branch that is out parted).
    #[serde(rename = "workspace.changes")]
    Changes {
        session: SessionId,
        /// Of a repository below the folder, as `repositories` names it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        against: Option<String>,
        #[serde(default, skip_serializing_if = "not")]
        base: bool,
    },
    /// The last commits, newest first: an array of [`CommitInfo`].
    #[serde(rename = "git.log")]
    GitLog {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        /// Of this branch or from this commit; the one that is out otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default = "fifty")]
        most: u32,
    },
    /// One commit, with what it changed.
    #[serde(rename = "git.show")]
    GitShow {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        commit: String,
    },
    /// Commits the files a person chose, each as they saw it (`digest`; absent: removed), with
    /// their message, on a new branch if `branch` (decision 0018). On the repository's own branch
    /// only with `onto_default`. Hooks do not run.
    #[serde(rename = "git.commit")]
    GitCommit {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        files: Vec<CopySeen>,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "not")]
        onto_default: bool,
        /// Where the person's own `~/.gitconfig` does not say who they are.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<Author>,
    },
    /// A commit message for the files a person chose, each as they saw it, from the model for
    /// short texts (W-43): it is sent their diff, cut at the host's limit, and the last subjects.
    /// What is kept from agents or protected is not sent. Nothing is committed. Refused while no
    /// model is chosen (`texts.choose`). Answers with a [`Suggested`].
    #[serde(rename = "git.message")]
    GitMessage {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        files: Vec<CopySeen>,
    },
    /// Sends the branch that is out to its remote, only as a fast-forward, with the person's own
    /// credentials, outside the sandbox (decision 0018). Answers with what git said.
    #[serde(rename = "git.push")]
    GitPush {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    /// Fetches the branch it follows and moves to it, only as a fast-forward.
    #[serde(rename = "git.pull")]
    GitPull {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    /// Has another branch out, by its name or a remote's (`origin/x`: then one of its own name is
    /// made from it), or a new one with `create`, from what is out or from `from`. Never with force:
    /// refused if changes would be lost, a protected name would change, or an agent is at work in
    /// the folder. Answers with a [`git::Switched`].
    #[serde(rename = "git.switch")]
    GitSwitch {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        branch: String,
        #[serde(default, skip_serializing_if = "not")]
        create: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
    },
    /// Asks the remote what it has now, and changes nothing of the folder or of any branch here.
    #[serde(rename = "git.fetch")]
    GitFetch {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    /// The branches there are, its own first and then the remotes', the latest first: an array of
    /// [`git::Branch`].
    #[serde(rename = "git.branches")]
    GitBranches {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    /// What GitHub has of the pull request of the branch that is out, by the person's own `gh`
    /// (decision 0040). Asked when a person presses for it, never by itself. Answers with a
    /// [`PullLook`].
    #[serde(rename = "pull.look")]
    PullLook {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    /// Opens one, of the branch that is out into `base`. Refused unless all of it is pushed.
    /// Answers with a [`PullOpened`].
    #[serde(rename = "pull.open")]
    PullOpen {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        title: String,
        body: String,
        base: String,
        #[serde(default, skip_serializing_if = "not")]
        draft: bool,
    },
    /// What an agent has changed in its own copy.
    #[serde(rename = "copy.changes")]
    CopyChanges { session: SessionId, agent: AgentId },
    /// Brings changes in, each as it was shown.
    #[serde(rename = "copy.bring")]
    CopyBring { session: SessionId, agent: AgentId, files: Vec<CopySeen> },
    /// Puts back what was there before the last that was brought in, as it was named.
    #[serde(rename = "copy.back")]
    CopyBack { session: SessionId, agent: AgentId, back: String },
    /// Takes over into the copy what has changed in the folder.
    #[serde(rename = "copy.renew")]
    CopyRenew { session: SessionId, agent: AgentId },
    /// Throws the copy away. With changes in it only if they are to be lost.
    #[serde(rename = "copy.remove")]
    CopyRemove {
        session: SessionId,
        agent: AgentId,
        #[serde(default)]
        lose: bool,
    },
    /// The harnesses this host can drive.
    #[serde(rename = "harness.list")]
    Harnesses {},
    /// Which of them runs the models of accounts of Axiom's from now on (decision 0023): one whose
    /// [`HarnessInfo::runs`] has some. Agents that run already keep theirs.
    #[serde(rename = "harness.choose")]
    HarnessChoose { harness: String },
    /// The model that writes short texts (decision 0023), a [`TextsModel`]; `null`: none, as
    /// until a person chooses one.
    #[serde(rename = "texts.chosen")]
    TextsChosen {},
    /// From now on short texts are written by this model of this connection: an account with a key
    /// or a server on this computer, never a plan's or a program's own. Answers as `texts.chosen`.
    #[serde(rename = "texts.choose")]
    TextsChoose { connection: String, model: String },
    /// Nothing writes short texts any more. So also when its connection is removed.
    #[serde(rename = "texts.off")]
    TextsOff {},
    /// What has been said of how programs are started: an array of [`ProgramInfo`].
    #[serde(rename = "program.list")]
    Programs {},
    /// Says how a program, or one account of it, is started; without `harness`, adds one that speaks
    /// ACP, with a name and a path. All of it is said anew. Answers with the harness. It is true of
    /// the next start.
    #[serde(rename = "program.set")]
    ProgramSet {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        harness: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        vars: Vec<VarSet>,
    },
    /// Takes away one the person added, or what was said of another.
    #[serde(rename = "program.remove")]
    ProgramRemove {
        harness: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// Changes what an agent runs on or may do, for its next run.
    #[serde(rename = "agent.set")]
    AgentSet {
        session: SessionId,
        agent: AgentId,
        #[serde(default)]
        execution: Option<Execution>,
        #[serde(default)]
        access: Option<Access>,
    },
    /// Says something to an agent. Starts a run, or is heard by the one that runs, before its next
    /// step. Answers with the run.
    #[serde(rename = "agent.prompt")]
    Prompt {
        session: SessionId,
        agent: AgentId,
        text: String,
        /// The client's own name for it. Said twice with the same, it is said once.
        #[serde(default)]
        key: Option<String>,
        /// Absent: now.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Moment>,
        /// What was sent up before ([`Call::AttachEnd`]), by name. With some, `text` may be empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        with: Vec<String>,
    },
    /// Something of `bytes` bytes is to be sent up, to go with what is said. Answers with its name,
    /// `attachment`.
    #[serde(rename = "attach.begin")]
    AttachBegin { name: String, bytes: u64 },
    /// The next bytes of it, in base64: at most [`ATTACH_PART`]. `at`: how many came before.
    #[serde(rename = "attach.part")]
    AttachPart { attachment: String, at: u64, data: String },
    /// All of it is there. Answers with [`Attached`].
    #[serde(rename = "attach.end")]
    AttachEnd { attachment: String },
    /// It is not to be said after all. What was said stays.
    #[serde(rename = "attach.drop")]
    AttachDrop { attachment: String },
    /// Its bytes from `at`, to be shown. Answers with [`AttachedPart`].
    #[serde(rename = "attach.read")]
    AttachRead { attachment: String, at: u64 },
    /// Takes back what a person said and the agent has not heard. Answers with its `text`, or with
    /// [`ErrorCode::Heard`].
    #[serde(rename = "prompt.take")]
    PromptTake { session: SessionId, agent: AgentId, item: ItemId },
    /// Says what waits as soon as the agent can hear it; to one that is not at work, at once, with
    /// all else that waits for it. Answers with the run.
    #[serde(rename = "prompt.now")]
    PromptNow { session: SessionId, agent: AgentId, item: ItemId },
    /// A person's answer.
    #[serde(rename = "request.answer")]
    Answer {
        session: SessionId,
        request: RequestId,
        answer: Answer,
        /// The question's digest, as it was shown.
        digest: String,
        /// With a no: why, for whoever asked to read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        words: Option<String>,
    },
    /// A person answers what an agent wants to know. All of it, and only what was shown.
    #[serde(rename = "question.answer")]
    QuestionAnswer {
        session: SessionId,
        question: QuestionId,
        /// The question's digest, as it was shown.
        digest: String,
        answers: Vec<Pick>,
    },
    /// A person puts it away: the agent hears that nobody answered.
    #[serde(rename = "question.dismiss")]
    QuestionDismiss { session: SessionId, question: QuestionId },
    /// An agent whose last run was cut short goes on. Refused unless `run` is that run and nothing of
    /// it runs. Answers with [`Continued`].
    #[serde(rename = "agent.continue")]
    Continue {
        session: SessionId,
        agent: AgentId,
        run: RunId,
        /// As [`Call::Prompt`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// Its program cannot take up what was said before: it begins again, with what its person
        /// said last.
        #[serde(default, skip_serializing_if = "not")]
        anew: bool,
    },
    /// Whether the computer is kept awake while agents work, and when its person wants that. Answers
    /// with [`Awake`].
    #[serde(rename = "awake.look")]
    AwakeLook {},
    #[serde(rename = "awake.set")]
    AwakeSet { stay: StayAwake },
    /// How the host is, for its person to read. Answers with [`Report`].
    #[serde(rename = "host.report")]
    HostReport {},
    /// What was used from `from` on and before `to` (milliseconds), and what it cost, as programs
    /// and providers said. Answers with [`UsageSum`].
    #[serde(rename = "usage.sum")]
    UsageSum {
        from: u64,
        to: u64,
        #[serde(default)]
        by: UsageBy,
        /// Minutes from UTC to where its person is, for whom a day begins at midnight. Absent: as
        /// on the host's computer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offset_minutes: Option<i32>,
    },
    /// A person has seen what an agent came to.
    #[serde(rename = "agent.seen")]
    Seen { session: SessionId, agent: AgentId },
    /// They want to see it again: what an agent came to last waits for them as it did, since when it
    /// ended. Without `agent`, of the one that ended last.
    #[serde(rename = "agent.unseen")]
    Unseen {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<AgentId>,
    },
    /// What waits for a person, in all sessions: questions, the longest first, and what agents came
    /// to that nobody has seen.
    #[serde(rename = "host.waiting")]
    Waiting {},
    /// How much of each account's plan is used, as far as the programs that ran on it said.
    #[serde(rename = "account.limits")]
    AccountLimits {},
    /// Shows a folder in the windows that are open, as where a session could begin. Nothing begins,
    /// and nothing is allowed. Answers with how many windows there are; with a prompt, which is put
    /// into the box there, also with how many characters of it were `hidden`.
    #[serde(rename = "window.open")]
    Open {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
    },
    #[serde(rename = "connection.list")]
    Connections {},
    /// Adds an account, a key or a server. The secret goes to the system's store and nowhere else.
    #[serde(rename = "connection.add")]
    ConnectionAdd {
        name: String,
        provider: String,
        /// For a server of one's own; a provider's own otherwise.
        #[serde(default)]
        url: Option<String>,
        #[serde(default)]
        secret: Option<SecretText>,
    },
    #[serde(rename = "connection.remove")]
    ConnectionRemove { connection: String },
    /// What can be used through a connection. Asks the provider.
    #[serde(rename = "model.list")]
    Models { connection: String },
    /// What providers and programs have said of their models, as it was kept: an array of
    /// [`ModelList`]. Nobody is asked.
    #[serde(rename = "model.known")]
    ModelsKnown {},
    /// What is known of one model of a connection, also of one that is in no list. Nobody is asked.
    #[serde(rename = "model.about")]
    ModelAbout { connection: String, model: String },
    /// A file of a session's folder, or of an agent's own copy of it, for its person to read.
    #[serde(rename = "file.read")]
    FileRead {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<AgentId>,
        path: String,
    },
    /// What a folder of it holds; `path` empty: the folder itself.
    #[serde(rename = "file.list")]
    FileList {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<AgentId>,
        #[serde(default)]
        path: String,
    },
    /// Files whose path fits what is typed, the best first: an array of paths.
    #[serde(rename = "file.find")]
    FileFind {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<AgentId>,
        words: String,
    },
    /// Lines of its files that hold what is looked for.
    #[serde(rename = "file.search")]
    FileSearch {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<AgentId>,
        words: String,
        /// Upper and lower case are told apart.
        #[serde(default, skip_serializing_if = "not")]
        case: bool,
        /// Only whole words.
        #[serde(default, skip_serializing_if = "not")]
        word: bool,
        /// `words` is a regular expression.
        #[serde(default, skip_serializing_if = "not")]
        regex: bool,
    },
    /// Opens a file in the person's editor, at a line (decision 0019). Only for a person's press.
    #[serde(rename = "file.open")]
    FileOpen {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<AgentId>,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
        /// One of `editor.list`; the first that was found otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        editor: Option<String>,
    },
    /// Shows a file in the system's file manager.
    #[serde(rename = "file.show")]
    FileShow {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<AgentId>,
        path: String,
    },
    /// Opens an address in the person's browser: `http` and `https` only, after they were shown all
    /// of it and pressed for it. Only a client with a window may say so. Answers with the `host`
    /// that is asked, as browsers spell it.
    #[serde(rename = "link.open")]
    LinkOpen { session: SessionId, url: String },
    /// The person's editors that were found: an array of [`EditorInfo`].
    #[serde(rename = "editor.list")]
    Editors {},
    /// What agents' programs run now, in all sessions: an array of [`JobInfo`], one for each
    /// program, `job` 0. Axiom's own agents' commands went with its loop (decision 0023).
    #[serde(rename = "job.list")]
    Jobs {},
    /// Stopped one of Axiom's own agents' commands. There are none any more: what a program runs
    /// ends with it.
    #[serde(rename = "job.stop")]
    JobStop { session: SessionId, agent: AgentId, job: u32 },
    /// The folders a person has named or set up: an array of [`FolderInfo`].
    #[serde(rename = "folder.list")]
    Folders {},
    /// Says all of what is kept of a folder, by its path; it is added if it is not known. Answers
    /// with it.
    #[serde(rename = "folder.set")]
    FolderSet {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "not")]
        pinned: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        execution: Option<Execution>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<Access>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        commands: Vec<FolderCommand>,
    },
    /// Forgets what is kept of a folder. Its sessions stay.
    #[serde(rename = "folder.remove")]
    FolderRemove { id: String },
    /// What is started at a time (decision 0027): an array of [`ScheduleInfo`], as they were made.
    #[serde(rename = "schedule.list")]
    Schedules {},
    /// Says all of a schedule; without `id`, adds one. It is checked as `agent.add` is. Answers with
    /// the [`ScheduleInfo`]. What it starts is asked about as anything a person starts.
    #[serde(rename = "schedule.set")]
    ScheduleSet {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(flatten)]
        what: Schedule,
        #[serde(default = "yes")]
        on: bool,
    },
    /// Turns it on, from now, or off. What it has started goes on.
    #[serde(rename = "schedule.turn")]
    ScheduleTurn { id: String, on: bool },
    /// Starts it now, also while it is off. Its times stay as they are. Answers with the session.
    #[serde(rename = "schedule.run")]
    ScheduleRun { id: String },
    /// Forgets it. The sessions it has started stay.
    #[serde(rename = "schedule.remove")]
    ScheduleRemove { id: String },
    /// Opens a terminal of the person's own in a session's folder (decision 0022); `command` is typed
    /// into it, as a folder's command. Answers with its id.
    #[serde(rename = "terminal.open")]
    TerminalOpen {
        session: SessionId,
        cols: u16,
        rows: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// The terminals there are: an array of [`TerminalInfo`].
    #[serde(rename = "terminal.list")]
    Terminals {},
    /// Its screen, once its version is past `seen`, or as it is after a while. A [`Screen`].
    #[serde(rename = "terminal.screen")]
    TerminalScreen {
        terminal: String,
        #[serde(default)]
        seen: u64,
    },
    /// What the person typed or pasted, as a terminal is sent it.
    #[serde(rename = "terminal.input")]
    TerminalInput { terminal: String, text: String },
    #[serde(rename = "terminal.resize")]
    TerminalResize { terminal: String, cols: u16, rows: u16 },
    /// Shows it so many lines back from the end; 0: the end.
    #[serde(rename = "terminal.scroll")]
    TerminalScroll { terminal: String, back: u32 },
    /// Ends it and all it runs. While something runs in front, only with `force`.
    #[serde(rename = "terminal.close")]
    TerminalClose {
        terminal: String,
        #[serde(default, skip_serializing_if = "not")]
        force: bool,
    },
    /// The browsers agents have open: an array of [`BrowserInfo`].
    #[serde(rename = "browser.list")]
    Browsers {},
    /// Opens what an agent's job serves at `port` in that agent's browser, started if need be.
    #[serde(rename = "browser.open")]
    BrowserOpen { session: SessionId, agent: AgentId, port: u16 },
    /// Its view, once its version is past `seen`, or as it is after a while. A [`BrowserView`].
    #[serde(rename = "browser.view")]
    BrowserView {
        session: SessionId,
        agent: AgentId,
        #[serde(default)]
        seen: u64,
    },
    /// Its person takes the page, or gives it back.
    #[serde(rename = "browser.hold")]
    BrowserHold { session: SessionId, agent: AgentId, person: bool },
    #[serde(rename = "browser.input")]
    BrowserInput { session: SessionId, agent: AgentId, input: BrowserInput },
    /// How large the page is, and whether it is dark.
    #[serde(rename = "browser.size")]
    BrowserSize { session: SessionId, agent: AgentId, width: u32, height: u32, dark: bool },
    /// What is at a point of the page. A [`Pointed`].
    #[serde(rename = "browser.point")]
    BrowserPoint { session: SessionId, agent: AgentId, x: f64, y: f64 },
    #[serde(rename = "browser.close")]
    BrowserClose { session: SessionId, agent: AgentId },
    /// The record of what was done, after `after`. With `session`: only what was done in it, the
    /// last first, and before the entry `before` if that is said.
    #[serde(rename = "audit.read")]
    Audit {
        #[serde(default)]
        after: u64,
        #[serde(default = "two_hundred")]
        limit: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<u64>,
    },
    /// The conversations a program of the person's own (`claude`, `codex`; `account`: another
    /// account of it) has of a folder: a [`Looked`]. Its files are read for that, now and only then
    /// (decision 0026).
    #[serde(rename = "import.look")]
    ImportLook {
        folder: String,
        program: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// Brings some of them in, each as a session of the folder whose agent goes on with it: an array
    /// of [`Brought`]. One that is here already is not brought in again.
    #[serde(rename = "import.bring")]
    ImportBring {
        folder: String,
        program: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
        ids: Vec<String>,
        /// Of the agents, as in `agent.add`.
        access: Access,
        #[serde(default)]
        trust: bool,
    },
    /// Whether the program's own file of what was brought in is still as it was: an [`Original`], or
    /// `null` where there is none, or its agent has gone on with it here.
    #[serde(rename = "import.original")]
    ImportOriginal { session: SessionId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Once,
    /// Exactly this, by this agent, as long as the host runs.
    Session,
    Deny,
}

/// A secret on its way to the system's store. It is not shown.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretText(pub String);
impl std::fmt::Debug for SecretText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(secret)")
    }
}

/// An account, a key or a server: one way to reach a provider. There may be several.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Whether it has a secret.
    pub secret: bool,
    /// Whether that is in the system's store, and not only as long as the host runs.
    #[serde(default)]
    pub lasts: bool,
    /// Of an account of a program of the person's own: the command they sign in with, in a terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<String>,
    /// Why it cannot be used: an account of a ChatGPT plan that was signed in to before decision
    /// 0023, which can only be removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// What a provider says of a model. What it does not say is not there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    /// How hard it tries can be said: `efforts`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub effort: bool,
    /// As the model's provider calls them, the least first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    /// Which of `efforts` it tries at when it is told none, where that is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
    /// It is asked to think as much as it needs, as every model is that is known to take that. Not a
    /// choice.
    #[serde(default, skip_serializing_if = "not")]
    pub adaptive: bool,
    /// How fast it can be beside the standard, for a price.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speeds: Vec<String>,
}

/// What a provider or a program has said of the models it has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelList {
    /// [`Execution::harness`].
    pub harness: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// When it was said. 0: it is from its documentation.
    pub at: u64,
    pub models: Vec<ModelInfo>,
}
fn yes() -> bool {
    true
}
fn one() -> f64 {
    1.0
}
fn two_hundred() -> u32 {
    200
}
impl Call {
    /// `session.list` with its defaults.
    pub fn list() -> Self {
        Call::SessionList { limit: two_hundred(), offset: 0 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub call: Call,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Message {
    Ok {
        id: u64,
        result: Value,
    },
    Err {
        id: u64,
        error: WireError,
    },
    /// Events of one session, in order. What has been sent before is never sent again.
    Events {
        session: SessionId,
        events: Vec<Event>,
    },
    /// This client fell behind, or, with 0, its `after` is ahead of this history. Nothing more comes
    /// for the session until it follows again.
    Resync {
        session: SessionId,
        resync: u64,
    },
    /// The host cannot read or write this session, in words. Nothing more comes for it; a client
    /// does not follow again by itself.
    Fault {
        session: SessionId,
        fault: String,
    },
    /// What waits for a person is something else now, and how many there are: `host.waiting` says
    /// what. Sent to every client that has said hello.
    Waiting {
        waiting: usize,
    },
    /// What is known of accounts' plans is something else now: `account.limits` says what. A count of
    /// the changes. Sent to every client that has said hello.
    Limits {
        limits: u64,
    },
    /// Some session is there, called, arranged or at work other than before: `session.list` says
    /// how. The number only rises. Sent to every client that has said hello.
    Sessions {
        sessions: u64,
    },
    /// A person asked in a terminal for this folder to be shown. Only to windows.
    Open {
        open: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filled: Option<Filled>,
    },
}

/// How a client that has a window says hello.
pub const WINDOW: &str = "axiom-app/";

/// What `host.status` says of a session it cannot read or write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    pub session: SessionId,
    pub words: String,
}

/// The line of [`Message::Events`] around events that are already encoded.
pub fn events_line<'a>(
    session: &SessionId,
    events: impl IntoIterator<Item = &'a [u8]>,
) -> serde_json::Result<Vec<u8>> {
    let mut line = br#"{"session":"#.to_vec();
    serde_json::to_writer(&mut line, session)?;
    line.extend(br#","events":["#);
    for (n, e) in events.into_iter().enumerate() {
        if n > 0 {
            line.push(b',');
        }
        line.extend(e);
    }
    line.extend(b"]}");
    Ok(line)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{code}: {message}")]
pub struct WireError {
    pub code: ErrorCode,
    pub message: String,
}
impl WireError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Unauthorised,
    Protocol,
    BadRequest,
    NotFound,
    Busy,
    /// The agent has heard it already.
    Heard,
    Internal,
    #[serde(other)]
    Unknown,
}
impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

/// The event types this build knows.
pub const KNOWN: &[&str] = &[
    "session.created",
    "session.titled",
    "agent.added",
    "agent.changed",
    "agent.state",
    "run.started",
    "run.stopping",
    "run.ended",
    "item.started",
    "item.delta",
    "item.ended",
    "request.opened",
    "request.closed",
    "question.opened",
    "question.closed",
    "usage",
    "agent.context",
    "todo",
    "session.brought",
    "prompt.waits",
    "prompt.heard",
    "prompt.taken",
    "agent.hears",
];

impl Body {
    /// A body of a known type that did not decode: a fault of the sender, not a newer version.
    pub fn malformed(&self) -> bool {
        match self {
            Body::Unknown(v) => {
                v.get("type").and_then(Value::as_str).is_none_or(|t| KNOWN.contains(&t))
            }
            _ => false,
        }
    }
}

/// Splits a byte stream into lines, refusing lines over its limit.
pub struct Lines {
    buf: Vec<u8>,
    scanned: usize,
    limit: usize,
}
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("a line exceeds {0} bytes")]
pub struct LineTooLong(usize);

impl Default for Lines {
    fn default() -> Self {
        Self::new(MAX_LINE)
    }
}
impl Lines {
    pub fn new(limit: usize) -> Self {
        Self { buf: Vec::new(), scanned: 0, limit }
    }
    /// Bytes that are not yet taken as lines.
    pub fn waiting(&self) -> usize {
        self.buf.len()
    }
    /// For the lines after this one.
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
    }
    pub fn push(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
    }
    /// The next complete line without its newline, or `None` if more bytes are needed.
    pub fn next_line(&mut self) -> Result<Option<Vec<u8>>, LineTooLong> {
        match self.buf[self.scanned..].iter().position(|b| *b == b'\n') {
            Some(i) => {
                let end = self.scanned + i;
                if end > self.limit {
                    return Err(LineTooLong(self.limit));
                }
                let rest = self.buf.split_off(end + 1);
                let mut line = std::mem::replace(&mut self.buf, rest);
                line.pop();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                self.scanned = 0;
                Ok(Some(line))
            }
            None if self.buf.len() > self.limit => Err(LineTooLong(self.limit)),
            None => {
                self.scanned = self.buf.len();
                Ok(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn an_unknown_event_keeps_its_place() {
        let e: Event =
            serde_json::from_str(r#"{"seq":7,"at":1,"body":{"type":"x.new","n":1}}"#).unwrap();
        assert_eq!(e.seq, 7);
        assert!(matches!(e.body, Body::Unknown(_)));
        assert!(serde_json::to_string(&e).unwrap().contains("x.new"));
    }

    #[test]
    fn unknown_fields_and_states_are_tolerated() {
        let e: Body =
            serde_json::from_str(r#"{"type":"agent.state","agent":"a","state":"dozing","z":1}"#)
                .unwrap();
        assert_eq!(e, Body::AgentState { agent: AgentId("a".into()), state: AgentState::Unknown });
    }

    #[test]
    fn a_known_type_with_a_missing_field_is_not_taken_for_a_new_one() {
        // `untagged` fallback would hide a malformed known event; the host must notice instead.
        let b: Body = serde_json::from_str(r#"{"type":"item.delta","item":"i"}"#).unwrap();
        assert!(matches!(b, Body::Unknown(_)));
        assert!(b.malformed());
    }

    #[test]
    fn requests_have_one_shape() {
        let r = Request { id: 3, call: Call::Status {} };
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"id":3,"method":"host.status","params":{}}"#
        );
        let f: Request =
            serde_json::from_str(r#"{"id":1,"method":"session.follow","params":{"session":"s"}}"#)
                .unwrap();
        assert_eq!(f.call, Call::Follow { session: SessionId("s".into()), after: 0 });
    }

    #[test]
    fn ids_are_distinct_and_sorted_by_time() {
        let some = || (0..1000).map(|_| ItemId::new()).collect::<std::collections::BTreeSet<_>>();
        let a = some();
        assert_eq!(a.len(), 1000);
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b = some();
        assert!(a.last() < b.first(), "later ids sort later");
    }

    proptest! {
        #[test]
        fn any_chunking_gives_the_same_lines(
            lines in proptest::collection::vec("[^\\r\\n]{0,40}", 0..20),
            cuts in proptest::collection::vec(1usize..17, 0..200),
        ) {
            let mut bytes = Vec::new();
            for l in &lines { bytes.extend(l.as_bytes()); bytes.push(b'\n'); }
            let (mut s, mut got, mut at, mut k) = (Lines::default(), vec![], 0, 0);
            while at < bytes.len() {
                let n = cuts.get(k).copied().unwrap_or(9).min(bytes.len() - at);
                s.push(&bytes[at..at + n]);
                at += n; k += 1;
                while let Some(l) = s.next_line().unwrap() { got.push(String::from_utf8(l).unwrap()); }
            }
            prop_assert_eq!(got, lines);
        }

        #[test]
        fn decoding_never_panics(s in ".{0,200}") {
            let _ = serde_json::from_str::<Request>(&s);
            let _ = serde_json::from_str::<Event>(&s);
            let _ = script::Step::parse(&s);
        }
    }

    #[test]
    fn an_endless_line_is_refused() {
        let mut s = Lines::default();
        s.push(&vec![b'x'; MAX_LINE + 1]);
        assert_eq!(s.next_line(), Err(LineTooLong(MAX_LINE)));
    }

    #[test]
    fn a_long_line_is_refused_though_it_ends() {
        let mut s = Lines::new(8);
        s.push(b"12345678\n123456789\n");
        assert_eq!(s.next_line(), Ok(Some(b"12345678".to_vec())));
        assert_eq!(s.next_line(), Err(LineTooLong(8)));
        s.set_limit(9);
        assert_eq!(s.next_line(), Ok(Some(b"123456789".to_vec())));
    }

    #[test]
    fn events_encoded_apart_make_the_same_line() {
        let events: Vec<_> = (1..4)
            .map(|seq| Event {
                seq,
                at: 1,
                body: Body::SessionTitled { title: "t\"".into(), person: false },
            })
            .collect();
        let session = SessionId("s\"".into());
        let parts: Vec<_> = events.iter().map(|e| serde_json::to_vec(e).unwrap()).collect();
        let line = events_line(&session, parts.iter().map(Vec::as_slice)).unwrap();
        assert_eq!(line, serde_json::to_vec(&Message::Events { session, events }).unwrap());
    }

    #[test]
    fn a_list_has_defaults() {
        let r: Request =
            serde_json::from_str(r#"{"id":1,"method":"session.list","params":{}}"#).unwrap();
        assert_eq!(r.call, Call::SessionList { limit: 200, offset: 0 });
        assert_eq!(r.call, Call::list());
    }
}
