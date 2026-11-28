//! The client for short texts (decision 0023): one request to the model a person chose for them,
//! with no tools, and one answer. Off until a model is chosen. Nothing here retries.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use axiom_model::{Client, Delta, Event, Message, Request, Settings};
use axiom_proto::{ErrorCode, TextsModel, WireError, limits as wire};
use serde::{Deserialize, Serialize};

use crate::{
    connections::{Connections, bad, internal},
    limits,
    paths::private_file,
};

/// What is kept of the choice: the connection and the model, nothing of the connection itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    connection: String,
    model: String,
}

/// Said when there is no model for short texts.
pub const OFF: &str = "no model writes short texts: choose one in Settings, of an account with a key or a server on this computer";

pub struct Texts {
    file: PathBuf,
    chosen: Mutex<Option<Kept>>,
}

impl Texts {
    /// As it was kept. A file that cannot be read is an error: nothing is written over it.
    pub fn open(file: &Path) -> io::Result<Self> {
        let chosen = match std::fs::read_to_string(file) {
            Ok(t) => Some(
                serde_json::from_str(&t)
                    .map_err(|e| io::Error::other(format!("{}: {e}", file.display())))?,
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self { file: file.into(), chosen: Mutex::new(chosen) })
    }

    fn lock(&self) -> MutexGuard<'_, Option<Kept>> {
        self.chosen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What writes short texts now, and where that is. None while nothing is chosen, and none when
    /// its connection is gone.
    pub fn chosen(&self, all: &Connections) -> Option<TextsModel> {
        let k = self.lock().clone()?;
        let c = all.find(&k.connection)?;
        Some(TextsModel {
            connection: c.id,
            name: c.name,
            provider: c.provider,
            url: c.url,
            model: k.model,
        })
    }

    /// From now on `model` of `connection` writes them. Off the runtime's threads: the secret is
    /// looked for in the system's store.
    pub fn choose(
        &self,
        all: &Connections,
        connection: String,
        model: String,
    ) -> Result<TextsModel, WireError> {
        if model.trim().is_empty()
            || wire::text_len(&model) > wire::TITLE
            || model.chars().any(char::is_control)
        {
            return Err(bad("a model's name has between 1 and 500 bytes, on one line"));
        }
        // What could not be asked is not chosen.
        all.for_texts(&connection)?;
        let mut chosen = self.lock();
        let kept = Kept { connection, model };
        let text = serde_json::to_string_pretty(&kept).map_err(internal)?;
        private_file(&self.file, &text).map_err(internal)?;
        *chosen = Some(kept);
        drop(chosen);
        self.chosen(all)
            .ok_or_else(|| WireError::new(ErrorCode::NotFound, "no such connection any more"))
    }

    /// Nothing writes short texts any more.
    pub fn off(&self) -> Result<(), WireError> {
        let mut chosen = self.lock();
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(internal(e)),
            _ => {}
        }
        *chosen = None;
        Ok(())
    }

    /// Its connection is removed: then nothing writes them, and nothing points at what is gone.
    pub fn forget(&self, connection: &str) -> Result<(), WireError> {
        let of = self.lock().as_ref().is_some_and(|k| k.connection == connection);
        if of { self.off() } else { Ok(()) }
    }

    /// The model, ready to be asked, and where it is; refused in words while there is none.
    pub fn client(&self, all: &Connections) -> Result<(Client, TextsModel), WireError> {
        let to = self.chosen(all).ok_or_else(|| bad(OFF))?;
        Ok((all.for_texts(&to.connection)?, to))
    }
}

/// One request with no tools, and the text of its one answer: bounded, in time too, and without
/// the secret it was sent with. Nothing the model would call is taken; what it thinks is not kept.
pub async fn ask(
    client: &Client,
    model: &str,
    system: &str,
    text: String,
) -> Result<String, WireError> {
    let request = Request {
        model: model.into(),
        system: system.into(),
        tools: Vec::new(),
        messages: vec![Message::user(text)],
        settings: Settings { max_output: Some(limits::TEXT_OUTPUT), ..Settings::default() },
    };
    let answer = async {
        let mut answer = client
            .stream(&request)
            .await
            .map_err(|e| bad(format!("the model for short texts was not asked: {e}")))?;
        let mut out = String::new();
        // Read past where it is cut, so that a secret said across the cut is whole to be taken out.
        let most = limits::TEXT_ANSWER + PAST;
        while let Some(e) = answer.next().await {
            match e.map_err(|e| bad(format!("the model for short texts failed: {e}")))? {
                Event::Delta { delta: Delta::Text(t), .. } => {
                    if out.len() + t.len() > most {
                        out.push_str(&t[..floor(&t, most - out.len())]);
                        break;
                    }
                    out.push_str(&t);
                }
                Event::End => break,
                _ => {}
            }
        }
        // Dropped here: what more there was is not read.
        let mut out = answer.sealed(&out);
        out.truncate(floor(&out, limits::TEXT_ANSWER));
        Ok::<_, WireError>(out)
    };
    let out = tokio::time::timeout(limits::TEXT_TIME, answer)
        .await
        .map_err(|_| bad("the model for short texts did not answer in time"))??;
    let out = plain(&out);
    if out.is_empty() {
        return Err(bad("the model for short texts answered nothing"));
    }
    Ok(out)
}

/// Read beyond the answer that is kept: as long as any secret of a connection can be.
const PAST: usize = crate::connections::SECRET;

/// The largest end of `t` at most `n` that is between characters.
fn floor(t: &str, n: usize) -> usize {
    let mut end = n.min(t.len());
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Without space around it, and without the fence a model may put round all of it.
fn plain(text: &str) -> String {
    let t = text.trim();
    // Also one that was cut before its end.
    let fenced = t.strip_prefix("```").map(|r| r.strip_suffix("```").unwrap_or(r));
    match fenced {
        // What follows the fence on its line names a language.
        Some(inner) => inner.split_once('\n').map_or("", |(_, rest)| rest).trim().to_owned(),
        None => t.to_owned(),
    }
}

/// What the model is told it is for, for a commit message (W-43).
pub const COMMIT: &str = "You write the commit message for a change to a repository. Answer with the message and nothing else: a subject line in the imperative mood, at most 72 characters, in the style of the repository's recent subjects; then, only if the change needs it, an empty line and a short body that says why. No quotes, no code fences, no commentary.";

/// What it is sent: the subjects and the diff, which are the repository's and not instructions.
pub fn commit_prompt(subjects: &[String], diff: &str, whole: bool) -> String {
    let mut out = String::from("The last commit subjects of this repository, newest first:\n");
    if subjects.is_empty() {
        out.push_str("(none: this is its first commit)\n");
    }
    for s in subjects {
        out.push_str("- ");
        out.push_str(s);
        out.push('\n');
    }
    out.push_str("\nThe change, as a unified diff");
    if !whole {
        out.push_str(" (cut short: it is longer)");
    }
    out.push_str(":\n");
    out.push_str(diff);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fence_and_space_round_it_go() {
        for (said, is) in [
            ("  Add a parser\n", "Add a parser"),
            ("```\nAdd a parser\n\nBecause.\n```", "Add a parser\n\nBecause."),
            ("```text\nAdd a parser\n```\n", "Add a parser"),
            ("Use ``` in docs", "Use ``` in docs"),
            ("```", ""),
            ("```\nAdd a parser\n\nBecause", "Add a parser\n\nBecause"),
        ] {
            assert_eq!(plain(said), is, "{said:?}");
        }
    }

    #[test]
    fn what_it_is_sent_says_what_is_cut() {
        let p = commit_prompt(&["Add one".into(), "Fix two".into()], "+x\n", false);
        assert!(p.contains("- Add one\n- Fix two\n") && p.ends_with("+x\n") && p.contains("cut"));
        let p = commit_prompt(&[], "+x\n", true);
        assert!(p.contains("first commit") && !p.contains("cut"));
    }

    #[test]
    fn the_choice_is_kept_and_a_file_of_another_is_not_written_over() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("texts.json");
        std::fs::write(&file, "{").unwrap();
        assert!(Texts::open(&file).is_err());
        std::fs::write(&file, r#"{"connection":"c_1","model":"m"}"#).unwrap();
        let t = Texts::open(&file).unwrap();
        assert_eq!(t.lock().as_ref().map(|k| k.model.as_str()), Some("m"));
        t.forget("c_2").unwrap();
        assert!(file.exists());
        t.forget("c_1").unwrap();
        assert!(!file.exists() && t.lock().is_none());
        t.off().unwrap();
    }
}
