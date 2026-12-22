//! What a person gives an agent besides words (decision 0038). It comes in parts and is kept once by
//! its bytes in Axiom's own folder, out of every workspace; `attachments.json` beside the journal says
//! what each is. What it is, its bytes say and not its name. An agent gets a copy in its own folder,
//! named in the words it is told, and never the one that is kept.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use axiom_policy::Place;
use axiom_proto::{
    ATTACH_PART, ATTACHED_NOTE, AgentId, Attached, AttachedKind, AttachedPart, Call, ErrorCode,
    ItemId, MOST_ATTACHED, SessionId, WireError, now_ms,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    agents::Agents,
    connections::{bad, internal},
    files::picture,
    paths::{private_dir, private_file},
};

pub const PICTURE: u64 = 10 * 1024 * 1024;
pub const PIXELS: u64 = 40_000_000;
pub const FILE: u64 = 32 * 1024 * 1024;
pub const MESSAGE: u64 = 80 * 1024 * 1024;
pub const ALL: u64 = 2 * 1024 * 1024 * 1024;
/// Being sent up at once, by everybody.
const COMING: usize = 40;
/// Kept at all: the list is written whole each time.
const KEPT: usize = 5000;
const NAME: usize = 120;
/// What nobody has said within a day goes, and what nobody goes on sending within an hour.
const UNSAID: u64 = 24 * 60 * 60 * 1000;
const STALLED: u64 = 60 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    #[serde(flatten)]
    is: Attached,
    /// Of its bytes, and what they are called in the folder.
    digest: String,
    at: u64,
    /// It went with a message, and stays.
    #[serde(default)]
    said: bool,
    /// The sessions it was said in: with the last of them it goes (decision 0036).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sessions: Vec<SessionId>,
}

struct Coming {
    name: String,
    bytes: u64,
    came: u64,
    file: File,
    last: u64,
}

#[derive(Default)]
struct All {
    kept: Vec<Kept>,
    coming: HashMap<String, Coming>,
}

pub struct Attachments {
    folder: PathBuf,
    list: PathBuf,
    most: u64,
    all: Mutex<All>,
}

fn gone() -> WireError {
    WireError::new(ErrorCode::NotFound, "what was attached is not there any more: attach it again")
}

fn part(id: &str) -> String {
    format!("{id}.part")
}

impl Attachments {
    /// As they were kept. A list that cannot be read is an error: nothing is written over it, and
    /// nothing it may name is removed.
    pub fn open(data: &Path) -> io::Result<Self> {
        Self::open_with(data, ALL)
    }

    fn open_with(data: &Path, most: u64) -> io::Result<Self> {
        let (folder, list) = (data.join("attachments"), data.join("attachments.json"));
        let kept: Vec<Kept> = match std::fs::read_to_string(&list) {
            Ok(t) => serde_json::from_str(&t)
                .map_err(|e| io::Error::other(format!("{}: {e}", list.display())))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        private_dir(&folder)?;
        let a = Self { folder, list, most, all: Mutex::new(All { kept, ..All::default() }) };
        let mut all = a.lock();
        let _ = a.old(&mut all, now_ms());
        // What came while a host ended, and is named by nothing.
        let named: HashSet<&str> = all.kept.iter().map(|k| k.digest.as_str()).collect();
        for e in std::fs::read_dir(&a.folder)?.flatten() {
            if !e.file_name().to_str().is_some_and(|n| named.contains(n)) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        drop(all);
        Ok(a)
    }

    fn lock(&self) -> MutexGuard<'_, All> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self, kept: &[Kept]) -> Result<(), WireError> {
        private_file(&self.list, &serde_json::to_string(kept).map_err(internal)?).map_err(internal)
    }

    /// Takes these away: the list first, then bytes that nothing else is.
    fn remove(&self, all: &mut All, goes: impl Fn(&Kept) -> bool) -> Result<(), WireError> {
        let (out, stay): (Vec<Kept>, Vec<Kept>) = all.kept.iter().cloned().partition(goes);
        if out.is_empty() {
            return Ok(());
        }
        self.write(&stay)?;
        all.kept = stay;
        for k in out {
            if !all.kept.iter().any(|x| x.digest == k.digest) {
                let _ = std::fs::remove_file(self.folder.join(&k.digest));
            }
        }
        Ok(())
    }

    fn old(&self, all: &mut All, now: u64) -> Result<(), WireError> {
        let folder = &self.folder;
        all.coming.retain(|id, c| {
            let stays = now.saturating_sub(c.last) < STALLED;
            if !stays {
                let _ = std::fs::remove_file(folder.join(part(id)));
            }
            stays
        });
        self.remove(all, |k| !k.said && now.saturating_sub(k.at) >= UNSAID)
    }

    /// Bytes on the drive, each once, and those that are to come.
    fn held(all: &All) -> u64 {
        let each: HashMap<&str, u64> =
            all.kept.iter().map(|k| (k.digest.as_str(), k.is.bytes)).collect();
        each.values().chain(all.coming.values().map(|c| &c.bytes)).sum()
    }

    fn begin(&self, name: &str, bytes: u64) -> Result<Value, WireError> {
        let name = named(name);
        if secret_name(&name) {
            return Err(key(&name));
        }
        if bytes == 0 || bytes > FILE {
            return Err(bad(format!("{name} must have between 1 byte and 32 MiB")));
        }
        let (mut all, now) = (self.lock(), now_ms());
        self.old(&mut all, now)?;
        if all.coming.len() >= COMING {
            return Err(WireError::new(ErrorCode::Busy, "too much is being attached at once"));
        }
        // The oldest that nobody has said make room.
        while Self::held(&all) + bytes > self.most || all.kept.len() + all.coming.len() >= KEPT {
            let oldest = all.kept.iter().filter(|k| !k.said).min_by_key(|k| k.at);
            let Some(id) = oldest.map(|k| k.is.attachment.clone()) else {
                return Err(bad("there is no more room for what is attached to messages"));
            };
            self.remove(&mut all, |k| k.is.attachment == id)?;
        }
        let id = ItemId::new().0.replacen("i_", "at_", 1);
        let mut o = File::options();
        o.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let file = o.open(self.folder.join(part(&id))).map_err(internal)?;
        all.coming.insert(id.clone(), Coming { name, bytes, came: 0, file, last: now });
        Ok(json!({ "attachment": id }))
    }

    fn part(&self, id: &str, at: u64, data: &str) -> Result<Value, WireError> {
        if data.len() > ATTACH_PART.div_ceil(3) * 4 {
            return Err(bad("a part has at most 256 KiB"));
        }
        let data = STANDARD.decode(data).map_err(|_| bad("a part is in base64"))?;
        let mut all = self.lock();
        let c = all.coming.get_mut(id).ok_or_else(gone)?;
        if at != c.came || at + data.len() as u64 > c.bytes {
            return Err(bad("that is not the next part of it"));
        }
        // Where it belongs, also after one that was written in part.
        c.file.seek(SeekFrom::Start(at)).map_err(internal)?;
        c.file.write_all(&data).map_err(internal)?;
        c.came += data.len() as u64;
        c.last = now_ms();
        Ok(json!({}))
    }

    fn end(&self, id: &str) -> Result<Attached, WireError> {
        let mut all = self.lock();
        if all.coming.get(id).ok_or_else(gone)?.came != all.coming[id].bytes {
            return Err(bad("not all of it has come"));
        }
        let c = all.coming.remove(id).ok_or_else(gone)?;
        let from = self.folder.join(part(id));
        let r = self.whole(&mut all, id, c, &from);
        // Moved, the same as one that is kept, or refused.
        let _ = std::fs::remove_file(from);
        r
    }

    fn whole(
        &self,
        all: &mut All,
        id: &str,
        mut c: Coming,
        from: &Path,
    ) -> Result<Attached, WireError> {
        c.file.sync_all().map_err(internal)?;
        c.file.seek(SeekFrom::Start(0)).map_err(internal)?;
        let mut b = Vec::new();
        (&mut c.file).take(FILE + 1).read_to_end(&mut b).map_err(internal)?;
        drop(c.file);
        if b.len() as u64 != c.bytes {
            return Err(internal("it is not as long as what was sent"));
        }
        let is = what(id, c.name, &b)?;
        let digest = axiom_tools::fs::digest(&b);
        let to = self.folder.join(&digest);
        if !all.kept.iter().any(|k| k.digest == digest) {
            std::fs::rename(from, &to).map_err(internal)?;
        }
        let k = Kept { is: is.clone(), digest, at: now_ms(), said: false, sessions: Vec::new() };
        let mut kept = all.kept.clone();
        kept.push(k);
        self.write(&kept)?;
        all.kept = kept;
        Ok(is)
    }

    fn drop_one(&self, id: &str) -> Result<Value, WireError> {
        let mut all = self.lock();
        if all.coming.remove(id).is_some() {
            let _ = std::fs::remove_file(self.folder.join(part(id)));
        }
        self.remove(&mut all, |k| k.is.attachment == id && !k.said)?;
        Ok(json!({}))
    }

    fn read(&self, id: &str, at: u64) -> Result<AttachedPart, WireError> {
        let (digest, bytes) = {
            let all = self.lock();
            let k = all.kept.iter().find(|k| k.is.attachment == id).ok_or_else(gone)?;
            (k.digest.clone(), k.is.bytes)
        };
        let mut f = File::open(self.folder.join(digest)).map_err(|_| gone())?;
        f.seek(SeekFrom::Start(at.min(bytes))).map_err(internal)?;
        let mut b = Vec::new();
        f.take(ATTACH_PART as u64).read_to_end(&mut b).map_err(internal)?;
        let end = b.is_empty() || at.saturating_add(b.len() as u64) >= bytes;
        Ok(AttachedPart { data: STANDARD.encode(b), end })
    }

    /// The session is deleted: what was given in it, and in no other, goes too. Said again, there is
    /// nothing more to do.
    pub fn forget(&self, session: &SessionId) -> Result<(), WireError> {
        let mut all = self.lock();
        if !all.kept.iter().any(|k| k.sessions.contains(session)) {
            return Ok(());
        }
        self.remove(&mut all, |k| k.sessions.as_slice() == std::slice::from_ref(session))?;
        let mut kept = all.kept.clone();
        kept.iter_mut().for_each(|k| k.sessions.retain(|s| s != session));
        self.write(&kept)?;
        all.kept = kept;
        Ok(())
    }

    /// These go with a message: each is copied into `scratch`, where the agent can read it. What they
    /// are, and where, in the same order.
    fn give(
        &self,
        session: &SessionId,
        ids: &[String],
        scratch: &Place,
    ) -> Result<Vec<(Attached, String)>, WireError> {
        if ids.len() > MOST_ATTACHED {
            return Err(bad(format!("at most {MOST_ATTACHED} files go with one message")));
        }
        let mut all = self.lock();
        let mut these: Vec<Kept> = Vec::new();
        for id in ids {
            if these.iter().any(|k| k.is.attachment == *id) {
                return Err(bad("the same file is attached twice"));
            }
            these.push(all.kept.iter().find(|k| k.is.attachment == *id).ok_or_else(gone)?.clone());
        }
        if these.iter().map(|k| k.is.bytes).sum::<u64>() > MESSAGE {
            return Err(bad("what goes with one message has at most 80 MiB"));
        }
        // A folder that was not there: the agent writes beside it, and could have put a link in the
        // place of one that has a name it knows.
        let folder = scratch
            .join(&format!("attached-{}", ItemId::new().0))
            .map_err(|e| bad(e.to_string()))?;
        std::fs::create_dir(folder.as_path()).map_err(internal)?;
        let mut out = Vec::new();
        for (n, k) in these.iter().enumerate() {
            let to = folder.as_path().join(format!("{}-{}", n + 1, plain(&k.is.name)));
            if let Err(e) = copy(&self.folder.join(&k.digest), &to) {
                let _ = std::fs::remove_dir_all(folder.as_path());
                return Err(if e.kind() == io::ErrorKind::NotFound { gone() } else { internal(e) });
            }
            out.push((k.is.clone(), to.display().to_string()));
        }
        // Before the message is in the journal: one that is there never names what is gone.
        let mut kept = all.kept.clone();
        for k in kept.iter_mut().filter(|k| ids.contains(&k.is.attachment)) {
            k.said = true;
            if !k.sessions.contains(session) {
                k.sessions.push(session.clone());
            }
        }
        self.write(&kept)?;
        all.kept = kept;
        Ok(out)
    }
}

/// Whole, to a name that nothing has, to be read and not written.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let mut o = File::options();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o400);
    io::copy(&mut File::open(from)?, &mut o.open(to)?)?;
    Ok(())
}

/// The name without its folders and without what cannot be seen, not too long; its ending stays.
fn named(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let hides = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
                | '\u{e0000}'..='\u{e0fff}')
    };
    let s: String = last.chars().filter(|c| !hides(*c)).collect();
    let s = s.trim();
    if s.is_empty() || s == "." || s == ".." {
        return "file".into();
    }
    if s.len() <= NAME {
        return s.into();
    }
    let end = s.rfind('.').map(|i| &s[i..]).filter(|e| e.len() <= 12).unwrap_or_default();
    let mut to = NAME - end.len();
    while !s.is_char_boundary(to) {
        to -= 1;
    }
    format!("{}{end}", &s[..to])
}

/// As a file in the agent's folder is called, and in what it is told: nothing in it can be taken for
/// words, for a folder or for a shell's.
fn plain(name: &str) -> String {
    let c = |c: char| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' };
    name.chars().map(c).collect::<String>().trim_end_matches('.').to_owned()
}

/// Names that keys and passwords have.
fn secret_name(name: &str) -> bool {
    let n = name.to_lowercase();
    let whole = [
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
        "id_ecdsa_sk",
        "id_ed25519_sk",
        ".netrc",
        "_netrc",
        ".pgpass",
        ".git-credentials",
    ];
    whole.contains(&n.as_str())
        || [".ppk", ".p12", ".pfx", ".jks", ".keystore", ".kdbx"].iter().any(|e| n.ends_with(e))
}

fn key(name: &str) -> WireError {
    bad(format!("{name} looks like a key or a password, and is not given to an agent"))
}

/// Whether it begins as a private key does.
fn is_key(b: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&b[..b.len().min(200)]);
    let first = head.trim_start().lines().next().unwrap_or_default();
    first.starts_with("-----BEGIN") && first.contains("PRIVATE KEY")
        || first.starts_with("PuTTY-User-Key-File")
}

/// What it is, by its bytes; refused if it is a key or too large for what it is.
fn what(id: &str, name: String, b: &[u8]) -> Result<Attached, WireError> {
    if is_key(b) {
        return Err(key(&name));
    }
    let bytes = b.len() as u64;
    let size = picture(b).filter(|k| *k != "bmp").and_then(|_| size(b));
    let (kind, width, height) = match size {
        Some((w, h)) => {
            if bytes > PICTURE {
                return Err(bad(format!("{name}: a picture has at most 10 MiB")));
            }
            if u64::from(w) * u64::from(h) > PIXELS {
                return Err(bad(format!("{name}: a picture has at most 40 million pixels")));
            }
            (AttachedKind::Image, Some(w), Some(h))
        }
        None if !b.contains(&0) && std::str::from_utf8(b).is_ok() => {
            (AttachedKind::Text, None, None)
        }
        None => (AttachedKind::File, None, None),
    };
    Ok(Attached { attachment: id.into(), name, kind, bytes, width, height })
}

/// How large a picture says it is; None if it does not say it as it should.
fn size(b: &[u8]) -> Option<(u32, u32)> {
    let at = |i: usize, n: usize| b.get(i..i.checked_add(n)?);
    let big = |i| at(i, 2).map(|x| u32::from(x[0]) << 8 | u32::from(x[1]));
    let small = |i| at(i, 2).map(|x| u32::from(x[1]) << 8 | u32::from(x[0]));
    let three =
        |i| at(i, 3).map(|x| u32::from(x[2]) << 16 | u32::from(x[1]) << 8 | u32::from(x[0]));
    let (w, h) = match picture(b)? {
        "png" if at(12, 4)? == b"IHDR" => (big(16)? << 16 | big(18)?, big(20)? << 16 | big(22)?),
        "gif" => (small(6)?, small(8)?),
        "jpeg" => {
            let mut i = 2;
            loop {
                if *b.get(i)? != 0xFF {
                    return None;
                }
                match *b.get(i + 1)? {
                    0xFF => i += 1,
                    0x01 | 0xD0..=0xD8 => i += 2,
                    0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                        break (big(i + 7)?, big(i + 5)?);
                    }
                    0xD9 | 0xDA => return None,
                    _ => i += 2 + (big(i + 2)?.max(2) as usize),
                }
            }
        }
        "webp" => match at(12, 4)? {
            b"VP8X" => (three(24)? + 1, three(27)? + 1),
            b"VP8L" => {
                let n = small(21)? | small(23)? << 16;
                ((n & 0x3FFF) + 1, (n >> 14 & 0x3FFF) + 1)
            }
            b"VP8 " => (small(26)? & 0x3FFF, small(28)? & 0x3FFF),
            _ => return None,
        },
        _ => return None,
    };
    (w > 0 && h > 0).then_some((w, h))
}

/// Said to the agent under a person's words: what came with them, and where it can be read.
fn note(all: &[(Attached, String)]) -> String {
    let mut s = format!("{ATTACHED_NOTE}, as files you can read:");
    for (a, path) in all {
        let what = match (a.kind, a.width, a.height) {
            (AttachedKind::Image, Some(w), Some(h)) => format!("a picture, {w} x {h}"),
            (AttachedKind::Text, ..) => format!("text, {} bytes", a.bytes),
            _ => format!("{} bytes", a.bytes),
        };
        s += &format!("\n{path} ({what})");
    }
    s.push(')');
    s
}

/// A person's words with what goes with them: as the agent is told them, and what it was given.
pub async fn given(
    a: &Arc<Attachments>,
    agents: &Arc<Agents>,
    (session, agent): (&SessionId, &AgentId),
    text: String,
    ids: Vec<String>,
) -> Result<(String, Vec<Attached>), WireError> {
    if ids.is_empty() {
        return Ok((text, Vec::new()));
    }
    let (a, agents) = (a.clone(), agents.clone());
    let (session, agent) = (session.clone(), agent.clone());
    let f = move || {
        let scratch = agents.scratch_of(&agent, true)?;
        let all = a.give(&session, &ids, &scratch)?;
        let words = text.trim_end();
        let gap = if words.is_empty() { "" } else { "\n\n" };
        Ok((format!("{words}{gap}{}", note(&all)), all.into_iter().map(|x| x.0).collect()))
    };
    tokio::task::spawn_blocking(f).await.map_err(internal)?
}

pub async fn handle(a: &Arc<Attachments>, c: Call) -> Result<Value, WireError> {
    let a = a.clone();
    let f = move || match c {
        Call::AttachBegin { name, bytes } => a.begin(&name, bytes),
        Call::AttachPart { attachment, at, data } => a.part(&attachment, at, &data),
        Call::AttachEnd { attachment } => {
            serde_json::to_value(a.end(&attachment)?).map_err(internal)
        }
        Call::AttachDrop { attachment } => a.drop_one(&attachment),
        Call::AttachRead { attachment, at } => {
            serde_json::to_value(a.read(&attachment, at)?).map_err(internal)
        }
        _ => Err(bad("that is not about what is attached")),
    };
    tokio::task::spawn_blocking(f).await.map_err(internal)?
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b
    }

    fn up(a: &Attachments, name: &str, b: &[u8]) -> Result<Attached, WireError> {
        let id = a.begin(name, b.len() as u64)?["attachment"].as_str().unwrap().to_owned();
        for (i, p) in b.chunks(ATTACH_PART).enumerate() {
            a.part(&id, (i * ATTACH_PART) as u64, &STANDARD.encode(p))?;
        }
        a.end(&id)
    }

    fn on_drive(a: &Attachments) -> usize {
        std::fs::read_dir(&a.folder).unwrap().count()
    }

    #[test]
    fn what_it_is_its_bytes_say() {
        let kind = |b: &[u8]| {
            let w = what("x", "a.png".into(), b).unwrap();
            (w.kind, w.width, w.height)
        };
        let is = |w, h| (AttachedKind::Image, Some(w), Some(h));
        assert_eq!(kind(&png(3, 70_000)), is(3, 70_000));
        assert_eq!(kind(b"GIF89a\x02\x01\x03\0\0"), is(258, 3));
        let jpeg = b"\xFF\xD8\xFF\xE0\0\x04ab\xFF\xC2\0\x0b\x08\0\x05\0\x09\0\0";
        assert_eq!(kind(jpeg), is(9, 5));
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0".to_vec();
        webp.extend([4, 0, 0, 6, 0, 0]);
        assert_eq!(kind(&webp), is(5, 7));
        assert_eq!(kind(b"<svg/>"), (AttachedKind::Text, None, None));
        assert_eq!(kind(b"\0\x01"), (AttachedKind::File, None, None));
        // One that does not say how large it is is no picture; no cut of one is trouble.
        for whole in [png(3, 4), jpeg.to_vec(), webp] {
            for n in 1..whole.len() {
                let _ = what("x", "a".into(), &whole[..n]).unwrap();
            }
        }
        assert!(what("x", "a".into(), &png(10_000, 10_000)).is_err());
        assert!(what("x", "a".into(), b"-----BEGIN OPENSSH PRIVATE KEY-----\nx").is_err());
    }

    #[test]
    fn a_name_is_only_a_name() {
        assert_eq!(named("/home/me/a b.png"), "a b.png");
        assert_eq!(named("C:\\x\\..\\y\u{202e}gnp.txt\n"), "ygnp.txt");
        for n in ["", "..", "a/", "\u{200b}"] {
            assert_eq!(named(n), "file", "{n:?}");
        }
        let long = named(&format!("{}.png", "é".repeat(200)));
        assert!(long.len() <= NAME && long.ends_with(".png"));
        assert_eq!(plain("a b)\u{2003}$(x).png"), "a_b____x_.png");
    }

    #[test]
    fn what_nobody_says_goes_and_what_was_said_stays() {
        let d = tempfile::tempdir().unwrap();
        let a = Attachments::open_with(d.path(), 100).unwrap();
        let first = up(&a, "a.txt", &[b'a'; 40]).unwrap();
        // The same bytes are kept once.
        let same = up(&a, "b.txt", &[b'a'; 40]).unwrap();
        assert_ne!(first.attachment, same.attachment);
        assert_eq!(on_drive(&a), 1);
        let scratch = Place::new(d.path().canonicalize().unwrap()).unwrap();
        let given = a
            .give(&SessionId("s".into()), std::slice::from_ref(&first.attachment), &scratch)
            .unwrap();
        assert_eq!(std::fs::read(&given[0].1).unwrap(), [b'a'; 40]);
        a.drop_one(&first.attachment).unwrap();
        a.drop_one(&same.attachment).unwrap();
        assert!(a.read(&first.attachment, 0).unwrap().end);
        assert!(a.read(&same.attachment, 0).is_err());
        // Room is made by what was not said, the oldest first, and by nothing else.
        let second = up(&a, "c.txt", &[b'c'; 50]).unwrap();
        up(&a, "d.txt", &[b'd'; 30]).unwrap();
        assert!(a.read(&second.attachment, 0).is_err());
        assert!(up(&a, "e.txt", &[b'e'; 61]).is_err());
        a.read(&first.attachment, 0).unwrap();
        // Again after a day, and after a host that ended while something came.
        let id = a.begin("half", 10).unwrap()["attachment"].as_str().unwrap().to_owned();
        a.old(&mut a.lock(), now_ms() + UNSAID).unwrap();
        assert!(a.part(&id, 0, "").is_err());
        assert_eq!(on_drive(&a), 1);
        std::fs::write(a.folder.join("at_1.part"), "x").unwrap();
        drop(a);
        let a = Attachments::open_with(d.path(), 100).unwrap();
        assert_eq!(on_drive(&a), 1);
        assert_eq!(a.read(&first.attachment, 0).unwrap().data, STANDARD.encode([b'a'; 40]));
    }

    #[test]
    fn parts_come_in_order_and_no_more_than_was_said() {
        let d = tempfile::tempdir().unwrap();
        let a = Attachments::open_with(d.path(), 100).unwrap();
        for (name, bytes) in [("a", 0), ("a", FILE + 1), ("id_ed25519", 5), ("x/My.PFX", 5)] {
            assert!(a.begin(name, bytes).is_err(), "{name} {bytes}");
        }
        let id = a.begin("a", 3).unwrap()["attachment"].as_str().unwrap().to_owned();
        assert!(a.part(&id, 1, "YQ==").is_err());
        assert!(a.part(&id, 0, "YWJjZA==").is_err());
        assert!(a.part(&id, 0, "?").is_err());
        a.part(&id, 0, "YWI=").unwrap();
        assert!(a.end(&id).is_err());
        a.part(&id, 2, "Yw==").unwrap();
        assert_eq!(a.end(&id).unwrap().bytes, 3);
        assert!(a.end(&id).is_err());
    }
}
