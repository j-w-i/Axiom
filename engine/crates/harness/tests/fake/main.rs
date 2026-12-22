//! An agent that plays a script, for the tests. It is started under another name in a folder of its
//! own, and finds there what to do: `script.jsonl`, a step on each line. What it was started with goes
//! to `seen.json`, what it was told to `heard.jsonl`. A step `{"mcp": {"name", "arguments"}}` uses a
//! tool of the first MCP server it was given with its session, or, as Pi is, in its folder's
//! `mcp.json`, as a harness would: started as it was told, once; with `"quits": ms` it gives up on it
//! after that long. The answer, `{"text", "ok"}`, is known as the step's `as` and goes to `used.jsonl`.
//! A step `{"sh": command}` changes files as a harness's own tool would: `/bin/sh` runs the command
//! in the folder the program was started in, with nothing of its input or output, and is waited
//! for; with `"wait": false` it is left to run. The command can be what was heard (`"$p/..."`), but
//! for what Axiom says before a person's words.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stderr)]

use std::{
    collections::BTreeMap,
    io::{BufRead, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::Duration,
};

use serde_json::{Value, json};

fn main() {
    let dir = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let cwd = std::env::current_dir().unwrap();
    let seen = json!({"args": args, "env": env, "cwd": cwd.to_str().unwrap()});
    std::fs::write(dir.join("seen.json"), seen.to_string()).unwrap();
    if args == ["--version"] {
        let v = std::fs::read(dir.join("version")).unwrap_or_default();
        std::io::stdout().write_all(&v).unwrap();
        std::io::stdout().flush().unwrap();
        if v.is_empty() {
            std::process::exit(3);
        }
        return;
    }
    let script = std::fs::read_to_string(dir.join("script.jsonl")).unwrap();
    let mut heard = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("heard.jsonl"))
        .unwrap();
    let mut known: BTreeMap<String, Value> = BTreeMap::new();
    // The servers it was given, and the one it has started.
    let mut given = Value::Null;
    let mut server: Option<Server> = None;
    let mut stdin = std::io::stdin().lock();
    let mut hear = move || -> Option<Value> {
        let mut l = String::new();
        if stdin.read_line(&mut l).unwrap_or(0) == 0 {
            return None;
        }
        heard.write_all(l.as_bytes()).unwrap();
        Some(serde_json::from_str(&l).expect("it is told JSON"))
    };
    let out = |b: &[u8]| {
        let mut o = std::io::stdout().lock();
        // Nobody reads it any more: an agent dies of that.
        if o.write_all(b).and_then(|()| o.flush()).is_err() {
            std::process::exit(98);
        }
    };
    for line in script.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("//")) {
        let s: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
        let name = s["as"].as_str().unwrap_or("it").to_owned();
        if let Some(p) = s.get("hear").or(s.get("until")) {
            loop {
                let Some(v) = hear() else { std::process::exit(96) };
                if let Some(m) = v["params"]["mcpServers"].as_array().and_then(|m| m.first()) {
                    given = m.clone();
                }
                // As Codex is, with its thread.
                let of = &v["params"]["config"]["mcp_servers.axiom"];
                if of.is_object() {
                    given = json!({"command": of["command"], "args": of["args"], "env": []});
                }
                if fits(p, &v) {
                    known.insert(name.clone(), v);
                    break;
                }
                if s.get("hear").is_some() {
                    eprintln!("expected {p}, heard {v}");
                    std::process::exit(97);
                }
            }
        }
        if let Some(c) = s.get("mcp") {
            let mut c = c.clone();
            fill(&mut c, &known, 0);
            let server = server.get_or_insert_with(|| Server::start(&pi_given(&given, &env)));
            let r = match s["quits"].as_u64() {
                Some(ms) => server.quit(&c, ms),
                None => server.call(&c),
            };
            let line = json!({"call": c, "text": r["text"], "ok": r["ok"]});
            let mut used = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("used.jsonl"))
                .unwrap();
            used.write_all(format!("{line}\n").as_bytes()).unwrap();
            known.insert(name.clone(), r);
        }
        if let Some(c) = s.get("sh") {
            let mut c = c.clone();
            fill(&mut c, &known, 0);
            let mut sh = Command::new("/bin/sh");
            let c = c.as_str().expect("a command");
            // What Axiom tells it before a person's words is no command.
            let mut c = c;
            while let Some(rest) = c.strip_prefix("(This is from Axiom") {
                c = rest.split_once(")\n\n").map_or("", |x| x.1);
            }
            sh.arg("-c").arg(c).stdin(Stdio::null()).stdout(Stdio::null());
            match s["wait"] == false {
                true => std::mem::forget(sh.spawn().unwrap()),
                false => {
                    let done = sh.status().unwrap();
                    if !done.success() {
                        eprintln!("{c} came to {done}");
                    }
                }
            }
        }
        let times = s["times"].as_u64().unwrap_or(1);
        for n in 0..times {
            if let Some(v) = s.get("say") {
                let mut v = v.clone();
                fill(&mut v, &known, n);
                out(format!("{v}\n").as_bytes());
            }
            if let Some(t) = s["err"].as_str() {
                eprintln!("{t}");
            }
            if let Some(t) = s["raw"].as_str() {
                out(t.as_bytes());
            }
        }
        if let Some(n) = s["long"].as_u64() {
            out(&vec![b'x'; usize::try_from(n).unwrap()]);
        }
        if let Some(b) = s["bytes"].as_array() {
            let b: Vec<u8> = b.iter().map(|x| u8::try_from(x.as_u64().unwrap()).unwrap()).collect();
            out(&b);
        }
        if let Some(f) = s["touch"].as_str() {
            std::fs::write(dir.join(f), "").unwrap();
        }
        if let Some(ms) = s["sleep"].as_u64() {
            std::thread::sleep(Duration::from_millis(ms));
        }
        if s["serve"] == true {
            // A server of its own on this computer, as a program's command would start one.
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            std::thread::spawn(move || {
                for c in l.incoming().flatten() {
                    std::thread::spawn(move || serve(c));
                }
            });
            std::fs::write(dir.join("port"), port.to_string()).unwrap();
        }
        if let Some(mark) = s["child"].as_str() {
            let c = std::process::Command::new("/bin/sleep").arg(mark).spawn().unwrap();
            std::mem::forget(c);
        }
        if let Some(c) = s["exit"].as_i64() {
            std::process::exit(i32::try_from(c).unwrap());
        }
        if s["abort"] == true {
            std::process::abort();
        }
        if s["hang"] == true {
            std::thread::sleep(Duration::from_secs(600));
        }
    }
    while hear().is_some() {}
}

/// An MCP server, as it was given: `{"command", "args", "env": [{"name", "value"}]}`.
struct Server {
    _child: Child,
    to: ChildStdin,
    from: std::io::BufReader<ChildStdout>,
    n: u64,
}
/// What it was given; where that is not said with its session, as for Pi, the first server that its
/// folder's `mcp.json` names.
fn pi_given(given: &Value, env: &BTreeMap<String, String>) -> Value {
    let Some(dir) = env.get("PI_CODING_AGENT_DIR").filter(|_| given.is_null()) else {
        return given.clone();
    };
    let text = std::fs::read_to_string(std::path::Path::new(dir).join("mcp.json")).unwrap();
    let all: Value = serde_json::from_str(&text).unwrap();
    let (name, s) = all["mcpServers"].as_object().unwrap().iter().next().expect("a server");
    json!({"name": name, "command": s["command"], "args": s["args"], "env": []})
}

impl Server {
    fn start(given: &Value) -> Self {
        let text = |v: &Value| v.as_str().expect("a server it was given").to_owned();
        let args: Vec<String> = given["args"].as_array().into_iter().flatten().map(text).collect();
        let env = given["env"].as_array().into_iter().flatten();
        let mut c = Command::new(text(&given["command"]))
            .args(args)
            .env_clear()
            .envs(env.map(|e| (text(&e["name"]), text(&e["value"]))))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (to, from) = (c.stdin.take().unwrap(), c.stdout.take().unwrap());
        let mut s = Self { _child: c, to, from: std::io::BufReader::new(from), n: 0 };
        s.ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}}));
        s.say(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        s
    }
    fn say(&mut self, v: Value) {
        self.to.write_all(format!("{v}\n").as_bytes()).unwrap();
        self.to.flush().unwrap();
    }
    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.n += 1;
        let id = self.n;
        self.say(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut l = String::new();
            assert!(self.from.read_line(&mut l).unwrap() > 0, "the server ended");
            let v: Value = serde_json::from_str(&l).expect("it says JSON");
            if v["id"] == id {
                return v;
            }
        }
    }
    /// Uses a tool and waits no longer than that for it, as a client with a limit of its own.
    fn quit(&mut self, c: &Value, ms: u64) -> Value {
        self.n += 1;
        let id = self.n;
        self.say(json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": c}));
        std::thread::sleep(Duration::from_millis(ms));
        let params = json!({"requestId": id, "reason": "it takes too long"});
        self.say(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": params}));
        json!({"text": "it took too long", "ok": false})
    }
    fn call(&mut self, c: &Value) -> Value {
        let v = self.ask("tools/call", c.clone());
        let r = &v["result"];
        json!({"text": r["content"][0]["text"], "ok": r["isError"] == false})
    }
}

/// One page, to whoever asks.
fn serve(mut c: std::net::TcpStream) {
    let mut r = std::io::BufReader::new(c.try_clone().unwrap());
    let mut l = String::new();
    while r.read_line(&mut l).unwrap_or(0) > 2 {
        l.clear();
    }
    let page = "<!doctype html><title>Its own</title><p>Served by its program.</p>";
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        page.len()
    );
    let _ = c.write_all(head.as_bytes()).and_then(|()| c.write_all(page.as_bytes()));
}

/// Whether everything in `p` is in `v`.
fn fits(p: &Value, v: &Value) -> bool {
    match (p, v) {
        (Value::Object(p), Value::Object(v)) => {
            p.iter().all(|(k, p)| v.get(k).is_some_and(|v| fits(p, v)))
        }
        (Value::Array(p), Value::Array(v)) => {
            p.len() == v.len() && p.iter().zip(v).all(|(p, v)| fits(p, v))
        }
        // What Axiom tells it before what it was told may be passed over, one note after another.
        (Value::String(p), Value::String(v)) => {
            let mut v = v.as_str();
            loop {
                if p == v {
                    break true;
                }
                match v.strip_prefix("(This is from Axiom").and_then(|r| r.split_once(")\n\n")) {
                    Some((_, rest)) => v = rest,
                    None => break false,
                }
            }
        }
        _ => p == v,
    }
}

/// `"$a/b"` is what was heard as `a`, there at `/b`; `"$n"` counts.
fn fill(v: &mut Value, known: &BTreeMap<String, Value>, n: u64) {
    match v {
        Value::Object(m) => m.values_mut().for_each(|v| fill(v, known, n)),
        Value::Array(a) => a.iter_mut().for_each(|v| fill(v, known, n)),
        Value::String(s) => {
            if s == "$n" {
                *v = json!(format!("{n}"));
            } else if let Some(r) = s.strip_prefix('$') {
                let (name, at) = r.split_once('/').unwrap();
                *v = known[name].pointer(&format!("/{at}")).cloned().unwrap_or_default();
                // What Axiom told it before what it was told is not part of that.
                if let Value::String(text) = v {
                    let mut t = text.as_str();
                    while let Some(rest) = t.strip_prefix("(This is from Axiom") {
                        t = rest.split_once(")\n\n").map_or("", |x| x.1);
                    }
                    *v = json!(t);
                }
            }
        }
        _ => {}
    }
}
