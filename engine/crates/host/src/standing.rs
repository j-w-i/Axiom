//! What an agent's session was last told of it: whether it is in a run, and what of it waits for a
//! person. An agent may wait for several things at once, asked by its program and by Axiom's tools,
//! and its run may end meanwhile. All of it is said from here, one after the other: so nobody is
//! shown as at work who is not, and nobody goes on being shown as asking who was answered. Who gave
//! an agent work sees the same.

use std::{collections::BTreeMap, time::Instant};

use axiom_proto::{AgentState, Body};
use tokio::sync::Mutex;

use crate::{
    agents::Floor,
    said::{Refused, Say},
};

#[derive(Default)]
pub struct Standing(Mutex<Now>);

#[derive(Default)]
struct Now {
    /// It is in a run.
    on: bool,
    /// What it waits for a person's word on, by name.
    open: BTreeMap<String, Wants>,
    /// Since when it is as it is; not known of what was before this host.
    since: Option<Instant>,
}

/// Something a person's word is waited for.
#[derive(Debug, Clone)]
pub struct Wants {
    /// In a few words.
    pub what: String,
    pub since: Instant,
}

/// As another agent sees it.
#[derive(Debug, Clone)]
pub struct Seen {
    pub on: bool,
    pub waits: Vec<(String, Wants)>,
    pub since: Option<Instant>,
}

fn state(f: &Floor, state: AgentState) -> Say {
    Say::Event(Body::AgentState { agent: f.agent.clone(), state })
}

impl Standing {
    async fn put(&self, on: bool) {
        *self.0.lock().await = Now { on, open: BTreeMap::new(), since: Some(Instant::now()) };
    }

    /// A run begins. What one before waited for is over with it.
    pub async fn begins(&self) {
        self.put(true).await;
    }

    /// Its run is about to be said to be over: from here on nothing says that it is at work.
    pub async fn ends(&self) {
        self.put(false).await;
    }

    pub async fn on(&self) -> bool {
        self.0.lock().await.on
    }

    pub async fn seen(&self) -> Seen {
        let now = self.0.lock().await;
        let waits = now.open.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        Seen { on: now.on, waits, since: now.since }
    }

    /// Says `say`, and that it waits for a person: for `what`, in a few words. False, and nothing is
    /// said, outside a run: nobody asked it for anything.
    pub async fn waits(
        &self,
        f: &Floor,
        id: &str,
        what: &str,
        mut say: Vec<Say>,
    ) -> Result<bool, Refused> {
        let mut now = self.0.lock().await;
        if !now.on {
            return Ok(false);
        }
        say.push(state(f, AgentState::Asking));
        f.say(say).await?;
        if now.open.is_empty() {
            now.since = Some(Instant::now());
        }
        let wants = Wants { what: what.to_owned(), since: Instant::now() };
        now.open.insert(id.to_owned(), wants);
        Ok(true)
    }

    /// Says `say`, and that it is at work again, if it is and waits for nothing else.
    pub async fn goes_on(&self, f: &Floor, id: &str, mut say: Vec<Say>) -> Result<(), Refused> {
        let mut now = self.0.lock().await;
        if now.open.remove(id).is_some() && now.on && now.open.is_empty() {
            say.push(state(f, AgentState::Running));
            now.since = Some(Instant::now());
        }
        if say.is_empty() { Ok(()) } else { f.say(say).await }
    }
}
