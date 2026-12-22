//! What a person gives an agent besides words: pictures, long pastes, files (decision 0038).

use serde::{Deserialize, Serialize};

/// With one message.
pub const MOST_ATTACHED: usize = 20;
/// Bytes of one part that is sent up or read, before base64.
pub const ATTACH_PART: usize = 256 * 1024;
/// Begins the last paragraph of a message that has something with it: where the agent finds it. A
/// client shows `with` of the message in its place.
pub const ATTACHED_NOTE: &str = "(From Axiom: attached by the person";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachedKind {
    /// PNG, JPEG, GIF or WebP, by its bytes and not by its name.
    Image,
    Text,
    File,
    #[serde(other)]
    Unknown,
}

/// One that is whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attached {
    pub attachment: String,
    /// As its person's system calls it, without folders. To be shown, never to be opened.
    pub name: String,
    pub kind: AttachedKind,
    pub bytes: u64,
    /// Of a picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

/// Bytes of one, in base64, from where they were asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachedPart {
    pub data: String,
    /// Nothing comes after these.
    pub end: bool,
}
