//! What an agent's session was last told of it: whether it is in a run, and what of it waits for a
//! person. An agent may wait for several things at once, asked by its program and by Axiom's tools,
//! and its run may end meanwhile. All of it is said from here, one after the other: so nobody is
//! shown as at work who is not, and nobody goes on being shown as asking who was answered.

use std::collections::HashSet;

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
    open: HashSet<String>,
}

fn state(f: &Floor, state: AgentState) -> Say {
    Say::Event(Body::AgentState { agent: f.agent.clone(), state })
}

impl Standing {
    /// A run begins. What one before waited for is over with it.
    pub async fn begins(&self) {
        *self.0.lock().await = Now { on: true, open: HashSet::new() };
    }

    /// Its run is about to be said to be over: from here on nothing says that it is at work.
    pub async fn ends(&self) {
        *self.0.lock().await = Now::default();
    }

    pub async fn on(&self) -> bool {
        self.0.lock().await.on
    }

    /// Says `say`, and that it waits for a person. False, and nothing is said, outside a run: nobody
    /// asked it for anything.
    pub async fn waits(&self, f: &Floor, id: &str, mut say: Vec<Say>) -> Result<bool, Refused> {
        let mut now = self.0.lock().await;
        if !now.on {
            return Ok(false);
        }
        say.push(state(f, AgentState::Asking));
        f.say(say).await?;
        now.open.insert(id.to_owned());
        Ok(true)
    }

    /// Says `say`, and that it is at work again, if it is and waits for nothing else.
    pub async fn goes_on(&self, f: &Floor, id: &str, mut say: Vec<Say>) -> Result<(), Refused> {
        let mut now = self.0.lock().await;
        if now.open.remove(id) && now.on && now.open.is_empty() {
            say.push(state(f, AgentState::Running));
        }
        if say.is_empty() { Ok(()) } else { f.say(say).await }
    }
}
