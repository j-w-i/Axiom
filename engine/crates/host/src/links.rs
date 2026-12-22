//! A link opens in the person's own browser (T23): after they were shown all of its address and
//! pressed for it, never by itself, never for an agent. The host starts the system's opener on the
//! one spawn path, with the address as one argument.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use axiom_harness::find;
use axiom_policy::{PersonsOwn, Place};
use axiom_proto::{ErrorCode, SessionId, WireError};
use serde_json::{Value, json};

use crate::{
    agents::bad,
    editor::{Where, start},
    server::{State, off, person, workspace},
};

/// Of an address.
const LONGEST: usize = 4096;
/// A person presses; whatever is faster is none.
const APART: Duration = Duration::from_millis(500);

/// When the last was opened.
#[derive(Default)]
pub struct Links(Mutex<Option<Instant>>);

impl Links {
    fn again(&self) -> Result<(), WireError> {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|l| l.elapsed() < APART) {
            return Err(WireError::new(ErrorCode::Busy, "a link was opened this moment"));
        }
        *last = Some(Instant::now());
        Ok(())
    }
}

/// The address as a browser would read it. Only the web's: anything else names a program, a file or
/// another computer's folder (T23).
fn address(said: &str) -> Result<url::Url, WireError> {
    if said.len() > LONGEST {
        return Err(bad("the address is too long"));
    }
    // Neither what a person cannot see nor what reorders what they see.
    let hidden = |c: char| c.is_control() || c.is_whitespace() || unseen(c);
    if said.chars().any(hidden) {
        return Err(bad("the address holds characters that cannot be seen"));
    }
    let u = url::Url::parse(said).map_err(|e| bad(format!("that is no address: {e}")))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(bad(format!("only http and https are opened, not {}", u.scheme())));
    }
    // `https:evil.example` and `https:\\\\evil` are read as addresses, and look like something else.
    let after = said.split_once(':').map_or("", |s| s.1);
    if !after.starts_with("//") || after.starts_with("///") || said.contains('\\') {
        return Err(bad("that is not how an address is written"));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(bad("the address holds a name or a password"));
    }
    if u.host_str().is_none_or(str::is_empty) || u.as_str().len() > LONGEST {
        return Err(bad("the address names no computer, or is too long"));
    }
    Ok(u)
}

/// Characters without a look of their own, and those that change the order of others.
fn unseen(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// What opens an address on this system, and what it is told before it.
fn opener(w: &Where) -> Result<(Place, Vec<String>), WireError> {
    let here = |p: &str| {
        let p = Place::new(p).map_err(|e| bad(e.to_string()))?;
        if p.as_path().is_file() { Ok(p) } else { Err(bad(format!("{p} is not there"))) }
    };
    if cfg!(target_os = "macos") {
        Ok((here("/usr/bin/open")?, vec![]))
    } else if cfg!(windows) {
        let all = vec!["url.dll,FileProtocolHandler".to_owned()];
        Ok((here("C:\\Windows\\System32\\rundll32.exe")?, all))
    } else {
        let p = find::find("xdg-open", &w.path, &w.written).map_err(|e| bad(e.to_string()))?;
        Ok((p.place().clone(), vec![]))
    }
}

/// `link.open`: `window` says that a client with a window asks.
pub async fn open(
    st: &Arc<State>,
    session: SessionId,
    url: String,
    window: bool,
) -> Result<Value, WireError> {
    if !window {
        return Err(WireError::new(
            ErrorCode::Unauthorised,
            "a link is opened from Axiom's window only, by who presses it",
        ));
    }
    let u = address(&url)?;
    let folder = workspace(st, &session).await.unwrap_or_default();
    let w = st.agents.editors(st.agents.written(&st.store).await?)?;
    let (program, mut args) = opener(&w)?;
    st.links.again()?;
    person(st, &session, &folder, "link", format!("the browser opens {u}")).await?;
    args.push(u.to_string());
    let env = w.env_shown()?;
    let home = w.home.clone();
    off(move || start(program, args, env, &home, PersonsOwn::Link)).await?;
    Ok(json!({ "host": u.host_str() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_of_the_web_as_they_are_written() {
        for (said, is) in [
            ("https://example.com", "https://example.com/"),
            ("http://127.0.0.1:5173/a?b=c#d", "http://127.0.0.1:5173/a?b=c#d"),
            ("https://EXAMPLE.com/%2e%2e/a", "https://example.com/a"),
            ("https://b\u{fc}cher.example/\u{e9}", "https://xn--bcher-kva.example/%C3%A9"),
            ("https://example.com/?q=$(x)`y`;&|", "https://example.com/?q=$(x)`y`;&|"),
        ] {
            assert_eq!(address(said).map(|u| u.to_string()).as_deref(), Ok(is), "{said}");
        }
        for no in [
            "",
            "example.com",
            "/etc/passwd",
            "-a",
            "--help",
            "file:///etc/passwd",
            "smb://host/share",
            "\\\\host\\share",
            "mailto:a@example.com",
            "javascript:alert(1)",
            "data:text/html,x",
            "vscode://file/x",
            "ms-msdt:/id",
            "x-apple.systempreferences:",
            "ftp://example.com/",
            "https:example.com",
            "https:/example.com",
            "https:\\\\example.com",
            "https://example.com\\@evil.example",
            "https://",
            "https:///x",
            "https://example.com@evil.example/",
            "https://a:b@example.com/",
            "https://example.com/a b",
            "https://example.com/\n",
            "https://exam\u{200b}ple.com/",
            "https://example.com/\u{202e}gpj.exe",
            " https://example.com/",
        ] {
            assert!(address(no).is_err(), "{no:?}");
        }
        assert!(address(&format!("https://example.com/{}", "a".repeat(LONGEST))).is_err());
        // Longer once it is spelled out.
        assert!(address(&format!("https://example.com/{}", "\u{e9}".repeat(1500))).is_err());
    }

    #[test]
    fn not_faster_than_a_person() {
        let l = Links::default();
        assert!(l.again().is_ok());
        assert_eq!(l.again().map_err(|e| e.code), Err(ErrorCode::Busy));
    }
}
