//! The host: sessions, their journal, and the clients that follow them.
//!
//! Rules this crate keeps:
//! - nothing is sent to a client before it is in the journal;
//! - every queue is bounded; a client that cannot keep up is told to resynchronise;
//! - the listener is local, owned by one user, and needs a token (SI-20); there is no other.

mod agents;
mod arranged;
mod attachments;
pub mod awake;
mod catalogue;
mod changes;
pub mod client;
pub mod connections;
mod copies;
mod delegated;
mod desk;
mod editor;
mod faults;
mod files;
mod find;
mod folders;
mod handed;
pub mod hidden;
mod import;
mod limits;
mod links;
pub mod log;
pub mod mcp;
mod net;
mod outbox;
pub mod paths;
mod peers;
pub mod programs;
mod prompts;
mod pulls;
mod questions;
mod quota;
mod replay;
mod report;
mod repos;
mod said;
mod schedules;
mod server;
mod session;
pub mod signal;
mod standing;
mod store;
#[cfg(unix)]
mod terminals;
mod texts;
mod transcripts;
pub mod usage;
pub mod vault;
mod waiting;

pub use arranged::Now;
pub use quota::until;
pub use schedules::{Clock, SystemClock};
pub use server::{Config, Host, HostError};
