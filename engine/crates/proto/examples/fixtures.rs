//! Writes docs/protocol/fixtures.jsonl: one of every message and event body. The Dart tests decode
//! it, so a change here that the client does not know fails there.
// What it prints is what it is for.
#![allow(clippy::print_stdout)]

use axiom_proto::*;
use serde_json::json;

fn main() -> Result<(), serde_json::Error> {
    let (a, r, i, q) =
        (AgentId("a_1".into()), RunId("r_1".into()), ItemId("i_1".into()), RequestId("q_1".into()));
    let bodies = vec![
        Body::SessionCreated { title: "T".into(), workspace: Some("/w".into()) },
        Body::SessionTitled { title: "U".into(), person: true },
        Body::AgentAdded {
            agent: a.clone(),
            name: "Lead".into(),
            execution: Box::new(Execution {
                harness: "axiom".into(),
                provider: Some("anthropic".into()),
                model: Some("m".into()),
                connection: Some("c_2".into()),
                effort: Some("high".into()),
                environment: Some("e".into()),
                speed: Some("fast".into()),
            }),
            parent: Some(AgentId("a_0".into())),
            access: Some(Access::Ask),
            apart: true,
            from: Some(Box::new(Branched {
                agent: AgentId("a_0".into()),
                item: ItemId("i_0".into()),
                with: true,
            })),
            plan: true,
        },
        Body::AgentChanged {
            agent: a.clone(),
            execution: Box::new(Execution {
                harness: "axiom".into(),
                provider: None,
                model: Some("n".into()),
                connection: None,
                effort: None,
                environment: None,
                ..Execution::default()
            }),
            access: Some(Access::Work),
            plan: true,
        },
        Body::AgentState { agent: a.clone(), state: AgentState::Asking },
        Body::RunStarted { run: r.clone(), agent: a.clone(), why: None },
        Body::RunEnded {
            run: r.clone(),
            outcome: Outcome::Failed,
            error: Some("why".into()),
            limit: Some(Box::new(LimitStop {
                window: Some("5 hours".into()),
                resets_at: Some(1_795_600_000_000),
                billing: true,
            })),
        },
        Body::ItemStarted {
            item: i.clone(),
            run: r,
            agent: a.clone(),
            kind: ItemKind::Tool,
            name: "read".into(),
            args: Some(json!({"path": "x"})),
            args_cut: 0,
            key: None,
            with: Vec::new(),
        },
        Body::ItemDelta { item: i.clone(), text: "tö\n\"k\"".into() },
        Body::ItemEnded {
            item: i,
            outcome: Outcome::Interrupted,
            text: "t".into(),
            result: Some(json!({"lines": 3})),
            result_cut: 0,
        },
        Body::RequestOpened {
            request: q.clone(),
            agent: a.clone(),
            what: "w".into(),
            subject: "s".into(),
            scope: "c".into(),
            answerable: Answerable::Live,
            digest: "d".into(),
            item: Some(ItemId("i_1".into())),
            session: true,
        },
        Body::RequestClosed { request: q, answer: "once".into() },
        Body::Usage {
            agent: a,
            usage: Usage {
                input: Some(1),
                cache_read: Some(2),
                cache_write: Some(3),
                output: Some(4),
                reasoning: Some(5),
                context: Some(0.5),
                prompt: Some(6),
                cache_write_long: Some(7),
            },
            provenance: Provenance::Estimated,
            of: Covers::Turn,
            run: Some(RunId("r_1".into())),
            on: Some(Box::new(UsedOn {
                harness: "claude".into(),
                lane: Lane::Program,
                provider: Some("anthropic".into()),
                connection: Some("c_2".into()),
                model: Some("m".into()),
                answered: Some("m-1".into()),
                speed: Some("fast".into()),
            })),
            cost: Some(Box::new(Cost {
                amount: 0.25,
                currency: "USD".into(),
                provenance: Provenance::Estimated,
                of: Covers::Session,
            })),
            totals: vec![ModelTotal {
                model: Some("m-1".into()),
                usage: Usage { output: Some(8), ..Usage::default() },
                cost: None,
            }],
            cut: true,
            aside: true,
        },
        Body::Todo {
            agent: AgentId("a_1".into()),
            run: Some(RunId("r_1".into())),
            steps: vec![
                Todo { text: "Look".into(), state: TodoState::Done },
                Todo { text: "Do".into(), state: TodoState::Doing },
                Todo { text: "Say".into(), state: TodoState::Todo },
            ],
            text: Some("# P".into()),
        },
        Body::SessionBrought(Box::new(BroughtIn {
            agent: AgentId("a_1".into()),
            program: "claude".into(),
            id: "0b1f3c1e-1111-4222-8333-944455556666".into(),
            at: 2000,
            until: 40,
            left: LeftOut { messages: 12, lines: 1, secrets: 2, beginning: true, end: true },
        })),
        Body::AgentContext {
            agent: AgentId("a_1".into()),
            used: Some(84_000),
            window: Some(200_000),
            provenance: Provenance::Estimated,
        },
        Body::PromptWaits { agent: AgentId("a_1".into()), item: ItemId("i_3".into()), after: true },
        Body::PromptHeard {
            agent: AgentId("a_1".into()),
            items: vec![ItemId("i_3".into()), ItemId("i_4".into())],
        },
        Body::PromptTaken { agent: AgentId("a_1".into()), item: ItemId("i_5".into()) },
        Body::AgentHears { agent: AgentId("a_1".into()), how: Hears::After },
        Body::RunStopping { run: RunId("r_2".into()) },
        Body::QuestionOpened {
            question: QuestionId("w_1".into()),
            agent: AgentId("a_1".into()),
            run: Some(RunId("r_1".into())),
            asks: vec![
                Ask {
                    id: "1".into(),
                    head: "Store".into(),
                    text: "Which one?".into(),
                    options: vec![
                        AskOption {
                            id: "1".into(),
                            label: "SQLite".into(),
                            detail: "One file".into(),
                        },
                        AskOption {
                            id: "2".into(),
                            label: "Postgres".into(),
                            ..AskOption::default()
                        },
                    ],
                    many: true,
                    own: true,
                },
                Ask { id: "2".into(), text: "Its name?".into(), own: true, ..Ask::default() },
            ],
            digest: "d".into(),
        },
        Body::QuestionClosed {
            question: QuestionId("w_1".into()),
            how: questions::Closed::Answered,
            said: vec![
                Pick { id: "1".into(), options: vec!["2".into()], words: Some("or both".into()) },
                Pick { id: "2".into(), options: vec![], words: Some("Axiom".into()) },
            ],
        },
    ];
    let cut = vec![
        Event {
            seq: 13,
            at: 1013,
            body: Body::ItemStarted {
                item: ItemId("i_2".into()),
                run: RunId("r_1".into()),
                agent: AgentId("a_1".into()),
                kind: ItemKind::Tool,
                name: "write".into(),
                args: None,
                args_cut: 300_000,
                key: None,
                with: Vec::new(),
            },
        },
        Event {
            seq: 14,
            at: 1014,
            body: Body::ItemEnded {
                item: ItemId("i_2".into()),
                outcome: Outcome::Completed,
                text: String::new(),
                result: None,
                result_cut: 400_000,
            },
        },
    ];
    let session = SessionId("s_1".into());
    let events: Vec<_> = bodies
        .into_iter()
        .zip(1..)
        .map(|(body, seq)| Event { seq, at: 1000 + seq, body })
        .collect();
    let types: Vec<_> = KNOWN.to_vec();
    println!("{}", json!({"protocol": PROTOCOL, "types": types}));
    for m in [
        Message::Events { session: session.clone(), events },
        Message::Resync { session: session.clone(), resync: 9 },
        Message::Ok {
            id: 1,
            result: serde_json::to_value([SessionInfo {
                id: session,
                title: "T".into(),
                workspace: None,
                created: 1,
                updated: 2,
                last_seq: 3,
                running: true,
                arranged: Arranged::default(),
            }])?,
        },
        Message::Err { id: 2, error: WireError::new(ErrorCode::NotFound, "no") },
        Message::Fault { session: SessionId("s_1".into()), fault: "cannot be read".into() },
        Message::Ok {
            id: 3,
            result: json!({
                "version": "0", "pid": 4, "clients": 1, "runs": 0, "damaged": "why",
                "faults": [Fault { session: SessionId("s_1".into()), words: "w".into() }],
            }),
        },
        Message::Events { session: SessionId("s_1".into()), events: cut },
        Message::Ok {
            id: 4,
            result: serde_json::to_value([
                Limit {
                    of: "A run".into(),
                    what: "Steps".into(),
                    most: Some(200),
                    unit: Unit::Count,
                },
                Limit {
                    of: "A run".into(),
                    what: "Output tokens".into(),
                    most: None,
                    unit: Unit::Count,
                },
                Limit {
                    of: "Files".into(),
                    what: "One file".into(),
                    most: Some(1024),
                    unit: Unit::Bytes,
                },
                Limit {
                    of: "Files".into(),
                    what: "One command".into(),
                    most: Some(600),
                    unit: Unit::Seconds,
                },
            ])?,
        },
        Message::Ok {
            id: 7,
            result: serde_json::to_value([ModelList {
                harness: "axiom".into(),
                connection: Some("c_2".into()),
                at: 9,
                models: vec![ModelInfo {
                    id: "m".into(),
                    name: Some("M".into()),
                    context: Some(1000),
                    effort: true,
                    efforts: vec!["low".into(), "max".into()],
                    default_effort: Some("max".into()),
                    adaptive: true,
                    speeds: vec!["fast".into()],
                }],
            }])?,
        },
        Message::Ok {
            id: 8,
            result: serde_json::to_value([ProgramInfo {
                harness: "claude".into(),
                account: Some("c_2".into()),
                name: Some("N".into()),
                path: Some("/p".into()),
                args: vec!["a".into()],
                vars: vec![
                    VarInfo { name: "A".into(), value: Some("1".into()), lasts: true },
                    VarInfo { name: "B".into(), value: None, lasts: false },
                ],
            }])?,
        },
        Message::Ok {
            id: 9,
            result: serde_json::to_value(FileText {
                path: "a/b.png".into(),
                size: 8,
                digest: "d".into(),
                kind: "image".into(),
                text: Some("t".into()),
                image: Some("png".into()),
                bytes: Some("iVBORw0KGgo=".into()),
                whole: true,
            })?,
        },
        Message::Ok {
            id: 10,
            result: serde_json::to_value(FileList {
                path: "a".into(),
                entries: vec![
                    FileEntry { name: "b".into(), folder: true },
                    FileEntry { name: "c.rs".into(), folder: false },
                ],
                hidden: 2,
                whole: false,
            })?,
        },
        Message::Ok {
            id: 11,
            result: serde_json::to_value(Found {
                hits: vec![Hit { path: "a/c.rs".into(), line: 4, text: "fn x".into() }],
                files: 1,
                unread: 3,
                whole: false,
                ended: Some("too many files".into()),
            })?,
        },
        Message::Ok {
            id: 12,
            result: serde_json::to_value([JobInfo {
                session: SessionId("s_1".into()),
                agent: AgentId("a_1".into()),
                job: 2,
                command: "npm run dev".into(),
                age: 30,
                ended: Some("ended: exit 1".into()),
                last: "ready\n".into(),
                processes: vec![ProcessInfo {
                    pid: 41,
                    parent: 1,
                    name: "node".into(),
                    cpu_ms: 1500,
                    memory: 4096,
                    orphan: true,
                    ports: vec![5173],
                }],
            }])?,
        },
        Message::Ok {
            id: 13,
            result: serde_json::to_value([EditorInfo {
                id: "zed".into(),
                name: "Zed".into(),
                path: "/usr/local/bin/zed".into(),
            }])?,
        },
        Message::Ok {
            id: 14,
            result: serde_json::to_value([FolderInfo {
                id: "f_1".into(),
                path: "/w".into(),
                name: Some("Web".into()),
                pinned: true,
                execution: Some(Execution {
                    harness: "axiom".into(),
                    model: Some("m".into()),
                    connection: Some("c_2".into()),
                    ..Execution::default()
                }),
                access: Some(Access::Read),
                commands: vec![FolderCommand {
                    name: "Dev".into(),
                    command: "npm run dev".into(),
                    icon: Some("play".into()),
                    key: Some(1),
                }],
                moved: true,
            }])?,
        },
        Message::Ok {
            id: 15,
            result: serde_json::to_value([TerminalInfo {
                terminal: "t_1".into(),
                session: SessionId("s_1".into()),
                title: "vim".into(),
                busy: true,
                ended: Some("ended: exit 0".into()),
            }])?,
        },
        Message::Ok {
            id: 16,
            result: serde_json::to_value(Screen {
                terminal: "t_1".into(),
                version: 7,
                cols: 80,
                rows: vec![
                    vec![
                        Span { text: "$ ".into(), fg: None, bg: None, style: 0 },
                        Span {
                            text: "red".into(),
                            fg: Some("1".into()),
                            bg: Some("#102030".into()),
                            style: 17,
                        },
                    ],
                    vec![],
                ],
                cursor: Some((0, 5)),
                title: "T".into(),
                back: 3,
                most_back: 40,
                app_cursor: true,
                bracketed: true,
                alternate: true,
                mouse: terminal::Mouse::Drag,
                sgr: true,
                ended: None,
            })?,
        },
        Message::Ok {
            id: 17,
            result: serde_json::to_value(Changes {
                repository: true,
                branch: Some("topic".into()),
                files: vec![Changed {
                    path: "a.rs".into(),
                    what: "changed".into(),
                    digest: Some("d1".into()),
                    kept: Some("it is protected".into()),
                }],
                diff: "--- a.rs\n+++ a.rs\n".into(),
                whole: false,
                repositories: vec![String::new(), "api".into()],
                shown: Some("api".into()),
                upstream: Some("origin/topic".into()),
                ahead: Some(2),
                behind: Some(1),
                against: Some("main".into()),
                default_branch: Some("main".into()),
                hooks: true,
                remote: Some("origin".into()),
                remote_url: Some("git@example.com:a/b.git".into()),
            })?,
        },
        Message::Ok {
            id: 18,
            result: serde_json::to_value(CommitShown {
                commit: CommitInfo {
                    id: "c1".into(),
                    author: "Ada".into(),
                    at: 1_700_000_000,
                    subject: "S".into(),
                },
                message: "S\n\nB".into(),
                diff: "x".into(),
                whole: true,
            })?,
        },
        Message::Ok {
            id: 19,
            result: serde_json::to_value(Committed {
                commit: CommitInfo {
                    id: "c2".into(),
                    author: "Ada".into(),
                    at: 1,
                    subject: "T".into(),
                },
                branch: Some("b".into()),
                hooks: true,
                unsigned: true,
                changed: vec!["a.rs".into()],
            })?,
        },
        Message::Ok {
            id: 20,
            result: serde_json::to_value(vec![BrowserInfo {
                session: SessionId("s_1".into()),
                agent: AgentId("a_1".into()),
                url: "http://127.0.0.1:5173/".into(),
                title: "App".into(),
                person: true,
            }])?,
        },
        Message::Ok {
            id: 21,
            result: serde_json::to_value(BrowserView {
                version: 7,
                frame: Some("/9j/".into()),
                width: 1280,
                height: 800,
                url: "http://127.0.0.1:5173/".into(),
                title: "App".into(),
                person: true,
                dark: true,
                loading: false,
                refused: vec!["https://example.com/a.png".into()],
                ended: None,
            })?,
        },
        Message::Ok {
            id: 22,
            result: serde_json::to_value(Pointed {
                selector: "main > h1.big".into(),
                text: "Hello".into(),
                styles: vec![("font-size".into(), "32px".into())],
                rect: [8.0, 21.5, 300.0, 37.0],
                picture: Some("iVBO".into()),
                url: "http://127.0.0.1:5173/".into(),
            })?,
        },
        Message::Ok {
            id: 23,
            result: serde_json::to_value([HarnessInfo {
                asks: true,
                id: "dsh".into(),
                name: "DeepSeek Harness".into(),
                program: None,
                problem: Some("dsh is not in any of the folders that are looked in".into()),
                needs_trust: true,
                accounts_need_trust: true,
                access: vec![Access::Read, Access::Ask, Access::Work],
                effort: false,
                tells_limits: true,
                accounts: None,
                own: false,
                runs: vec!["anthropic".into(), "lm-studio".into()],
                chosen: true,
                install: Some("npm install -g @deepseek-ai/dsh@0.2.2-rc.5".into()),
            }])?,
        },
        Message::Ok {
            id: 24,
            result: serde_json::to_value(TextsModel {
                connection: "c_3".into(),
                name: "On my desk".into(),
                provider: "lm-studio".into(),
                url: Some("http://127.0.0.1:1234/v1".into()),
                model: "qwen3-4b".into(),
            })?,
        },
        Message::Ok {
            id: 25,
            result: serde_json::to_value(Suggested {
                message: "Add a parser\n\nIt reads more.".into(),
                to: TextsModel {
                    connection: "c_4".into(),
                    name: "Work".into(),
                    provider: "anthropic".into(),
                    url: None,
                    model: "claude-haiku-4-5".into(),
                },
                whole: false,
                left: vec![NotSent {
                    path: ".envrc".into(),
                    why: "it is protected: a shell runs what is written there".into(),
                }],
            })?,
        },
        Message::Ok {
            id: 26,
            result: serde_json::to_value(Looked {
                conversations: vec![
                    Conversation {
                        id: "0b1f3c1e-1111-4222-8333-944455556666".into(),
                        title: "Mend the parser".into(),
                        at: 1_766_000_000_000,
                        bytes: 48_213,
                        session: Some(SessionId("s_2".into())),
                    },
                    Conversation {
                        id: "7c2e".into(),
                        title: String::new(),
                        at: 1_765_000_000_000,
                        bytes: 900,
                        session: None,
                    },
                ],
                whole: false,
                packed: 3,
            })?,
        },
        Message::Ok {
            id: 27,
            result: serde_json::to_value([
                Brought {
                    id: "0b1f".into(),
                    session: Some(SessionId("s_2".into())),
                    before: true,
                    why: None,
                },
                Brought {
                    id: "7c2e".into(),
                    session: None,
                    before: false,
                    why: Some("it is not there any more".into()),
                },
            ])?,
        },
        Message::Ok {
            id: 28,
            result: serde_json::to_value(Original {
                agent: AgentId("a_1".into()),
                program: "claude".into(),
                state: OriginalState::Changed,
            })?,
        },
        Message::Open { open: "/w".into(), filled: None },
        Message::Open {
            open: "/w".into(),
            filled: Some(Filled { prompt: "Fix the cache.\nThen test it.".into(), hidden: 2 }),
        },
        Message::Ok {
            id: 40,
            result: serde_json::to_value(vec![
                ScheduleInfo {
                    id: "k_1".into(),
                    what: Schedule {
                        name: "Morning review".into(),
                        workspace: "/w".into(),
                        execution: Execution {
                            harness: "dsh".into(),
                            provider: Some("anthropic".into()),
                            model: Some("claude-opus-5-5".into()),
                            connection: Some("c_1".into()),
                            ..Execution::default()
                        },
                        access: Access::Ask,
                        trust: true,
                        apart: true,
                        text: "Look at what came in.".into(),
                        when: When::Daily { minute: 540, days: vec![1, 2, 3, 4, 5] },
                    },
                    on: true,
                    stopped: None,
                    next: Some(1_798_016_400_000),
                    past: vec![
                        Turn {
                            at: 1_797_930_000_000,
                            began: 1_797_937_200_000,
                            came: Came::Started,
                            session: Some(SessionId("s_1".into())),
                            agent: Some(AgentId("a_1".into())),
                            outcome: Some(Outcome::Failed),
                            words: Some("why".into()),
                            before: 2,
                        },
                        Turn {
                            at: 1_797_843_600_000,
                            began: 1_797_843_600_000,
                            came: Came::Skipped,
                            session: None,
                            agent: None,
                            outcome: None,
                            words: None,
                            before: 0,
                        },
                    ],
                },
                ScheduleInfo {
                    id: "k_2".into(),
                    what: Schedule {
                        name: "Once".into(),
                        workspace: "/w".into(),
                        execution: Execution { harness: "claude".into(), ..Execution::default() },
                        access: Access::Read,
                        trust: false,
                        apart: false,
                        text: "T".into(),
                        when: When::Once { day: "2026-12-24".into(), minute: 0 },
                    },
                    on: false,
                    stopped: Some("It failed 3 times in a row.".into()),
                    next: None,
                    past: vec![],
                },
                ScheduleInfo {
                    id: "k_3".into(),
                    what: Schedule {
                        name: "Often".into(),
                        workspace: "/w".into(),
                        execution: Execution { harness: "claude".into(), ..Execution::default() },
                        access: Access::Work,
                        trust: false,
                        apart: false,
                        text: "T".into(),
                        when: When::Every { minutes: 120 },
                    },
                    on: true,
                    stopped: None,
                    next: Some(1_797_937_200_000),
                    past: vec![],
                },
            ])?,
        },
        Message::Ok {
            id: 41,
            result: serde_json::to_value([
                AccountLimits {
                    harness: "claude".into(),
                    connection: Some("c_2".into()),
                    windows: vec![
                        PlanWindow {
                            id: "five_hour".into(),
                            name: "5 hours".into(),
                            kind: WindowKind::Session,
                            used: Some(0.83),
                            resets_at: Some(1_795_600_000_000),
                            minutes: Some(300),
                            reached: true,
                            provenance: Provenance::Reported,
                            at: 1_795_590_000_000,
                        },
                        PlanWindow {
                            id: "seven_day".into(),
                            name: "week".into(),
                            kind: WindowKind::Week,
                            used: None,
                            resets_at: None,
                            minutes: None,
                            reached: false,
                            provenance: Provenance::Reported,
                            at: 1,
                        },
                    ],
                },
                AccountLimits { harness: "codex".into(), connection: None, windows: vec![] },
            ])?,
        },
        Message::Ok {
            id: 42,
            result: serde_json::to_value([Waits {
                need: Need::Limit,
                snoozed: false,
                session: SessionId("s_1".into()),
                title: "T".into(),
                agent: AgentId("a_1".into()),
                name: "Lead".into(),
                request: None,
                question: None,
                run: None,
                what: String::new(),
                subject: "words".into(),
                at: 3,
                resets_at: Some(1_795_600_000_000),
            }])?,
        },
        Message::Limits { limits: 4 },
        Message::Ok {
            id: 130,
            result: serde_json::to_value([
                git::Branch {
                    name: "main".into(),
                    remote: false,
                    current: true,
                    upstream: Some("origin/main".into()),
                    at: 1_764_547_200,
                },
                git::Branch { name: "origin/topic".into(), remote: true, ..Default::default() },
            ])?,
        },
        Message::Ok {
            id: 131,
            result: serde_json::to_value(git::Switched {
                branch: "topic".into(),
                said: "topic is new, from origin/topic".into(),
            })?,
        },
        Message::Ok {
            id: 43,
            result: serde_json::to_value([Waits {
                need: Need::Question,
                snoozed: false,
                session: SessionId("s_1".into()),
                title: "T".into(),
                agent: AgentId("a_1".into()),
                name: "Lead".into(),
                request: None,
                question: Some(QuestionId("w_1".into())),
                run: None,
                what: "wants to know".into(),
                resets_at: None,
                subject: "Which one?".into(),
                at: 7,
            }])?,
        },
        Message::Ok {
            id: 44,
            result: serde_json::to_value([Waits {
                need: Need::Cut,
                snoozed: false,
                session: SessionId("s_1".into()),
                title: "T".into(),
                agent: AgentId("a_1".into()),
                name: "Lead".into(),
                request: None,
                question: None,
                resets_at: None,
                run: Some(RunId("r_1".into())),
                what: String::new(),
                subject: "The host ended while it worked.".into(),
                at: 7,
            }])?,
        },
        Message::Ok {
            id: 45,
            result: serde_json::to_value(Continued {
                run: Some(RunId("r_3".into())),
                anew: false,
            })?,
        },
        Message::Ok { id: 46, result: serde_json::to_value(Continued { run: None, anew: true })? },
        Message::Ok {
            id: 47,
            result: serde_json::to_value(Awake {
                stay: StayAwake::Plugged,
                held: Held::Unavailable,
                why: Some("no logind here".into()),
            })?,
        },
        Message::Events {
            session: SessionId("s_1".into()),
            events: [Why::Itself, Why::Continued]
                .into_iter()
                .zip(20..)
                .map(|(why, seq)| Event {
                    seq,
                    at: 1000 + seq,
                    body: Body::RunStarted {
                        run: RunId(format!("r_{seq}")),
                        agent: AgentId("a_1".into()),
                        why: Some(why),
                    },
                })
                .collect(),
        },
        Message::Sessions { sessions: 7 },
        Message::Ok {
            id: 48,
            result: serde_json::to_value([
                SessionInfo {
                    id: SessionId("s_2".into()),
                    title: "Pinned".into(),
                    workspace: None,
                    created: 1,
                    updated: 2,
                    last_seq: 3,
                    running: false,
                    arranged: Arranged {
                        pinned: true,
                        place: Some("i".into()),
                        titled_by: Some(PERSON.into()),
                        ..Arranged::default()
                    },
                },
                SessionInfo {
                    id: SessionId("s_3".into()),
                    title: "Later".into(),
                    workspace: None,
                    created: 1,
                    updated: 2,
                    last_seq: 3,
                    running: false,
                    arranged: Arranged {
                        snoozed_at: Some(5),
                        snoozed_until: Some(9),
                        ..Arranged::default()
                    },
                },
            ])?,
        },
        Message::Ok {
            id: 49,
            result: serde_json::to_value([Before {
                session: SessionId("s_4".into()),
                revision: 2,
                was: Arranged {
                    aside: Some(5),
                    aside_why: Some("after 14 days".into()),
                    ..Arranged::default()
                },
            }])?,
        },
        Message::Ok { id: 51, result: serde_json::to_value(AsideRule { days: Some(14) })? },
        Message::Ok {
            id: 50,
            result: serde_json::to_value([Waits {
                need: Need::Asks,
                session: SessionId("s_3".into()),
                title: "Later".into(),
                agent: AgentId("a_1".into()),
                name: "Main".into(),
                request: Some(RequestId("q_1".into())),
                question: None,
                resets_at: None,
                run: None,
                what: "Run".into(),
                subject: "make".into(),
                at: 4,
                snoozed: true,
            }])?,
        },
        Message::Ok {
            id: 60,
            result: serde_json::to_value(Searched {
                hits: vec![
                    FoundSession {
                        session: SessionId("s_5".into()),
                        title: "Retry".into(),
                        workspace: Some("/home/me/lantern".into()),
                        at: 9,
                        said: None,
                    },
                    FoundSession {
                        session: SessionId("s_6".into()),
                        title: "Net".into(),
                        workspace: None,
                        at: 7,
                        said: Some(FoundSaid {
                            agent: AgentId("a_1".into()),
                            item: ItemId("i_1".into()),
                            by: "Main".into(),
                            snippet: "\u{1F511} the retry of the retry".into(),
                            marks: vec![(6, 11), (19, 24)],
                        }),
                    },
                    FoundSession {
                        session: SessionId("s_7".into()),
                        title: "Mine".into(),
                        workspace: None,
                        at: 6,
                        said: Some(FoundSaid {
                            agent: AgentId("a_2".into()),
                            item: ItemId("i_2".into()),
                            by: String::new(),
                            snippet: "retry".into(),
                            marks: vec![(0, 5)],
                        }),
                    },
                ],
                building: true,
                more: true,
            })?,
        },
        Message::Ok { id: 61, result: serde_json::to_value(Searched::default())? },
        Message::Ok {
            id: 62,
            result: serde_json::to_value(Deleted {
                works: true,
                only: vec![
                    OnlyIn { agent: AgentId("a_1".into()), name: "Lead".into(), files: Some(3) },
                    OnlyIn { agent: AgentId("a_2".into()), name: "Reviewer".into(), files: None },
                ],
                ..Deleted::default()
            })?,
        },
        Message::Ok {
            id: 63,
            result: serde_json::to_value(Deleted { gone: true, ..Deleted::default() })?,
        },
        Message::Fault { session: SessionId("s_8".into()), fault: DELETED.into() },
        Message::Ok {
            id: 70,
            result: serde_json::to_value({
                let cost = |amount, lane, provenance| UsageCost {
                    amount,
                    currency: "USD".into(),
                    lane,
                    provenance,
                };
                let row = UsageRow {
                    key: Some("c_1".into()),
                    harness: Some("codex".into()),
                    input: Some(1200),
                    cache_read: Some(80),
                    output: Some(40),
                    provenance: Some(Provenance::Reported),
                    costs: vec![
                        cost(1.5, Lane::Program, Provenance::Estimated),
                        cost(0.25, Lane::Key, Provenance::Reported),
                    ],
                    runs: 3,
                    untold: 1,
                    unpriced: 2,
                    ..UsageRow::default()
                };
                UsageSum { all: row.clone(), rows: vec![row], more: 1 }
            })?,
        },
        Message::Ok {
            id: 71,
            result: serde_json::to_value(Report {
                version: "0.0.1".into(),
                os: "linux x86_64".into(),
                up: 61,
                clients: 1,
                runs: 0,
                journal: JournalStand { bytes: 4096, sessions: 2, schema: 7 },
                harnesses: vec![Runner { id: "claude".into(), found: true }],
                wrong: vec!["1 session cannot be read or written.".into()],
                faults: vec![Fault { session: SessionId("s_1".into()), words: "no".into() }],
                log: vec![Logged { at: 5, words: "session s_1: no".into() }],
                text: "Axiom 0.0.1 on linux x86_64, up 61 s\n".into(),
            })?,
        },
        // What a person gave with a message (decision 0038).
        Message::Ok {
            id: 80,
            result: serde_json::to_value([
                Attached {
                    attachment: "at_1".into(),
                    name: "a shot.png".into(),
                    kind: AttachedKind::Image,
                    bytes: 34_000,
                    width: Some(1200),
                    height: Some(800),
                },
                Attached {
                    attachment: "at_2".into(),
                    name: "log.txt".into(),
                    kind: AttachedKind::Text,
                    bytes: 8,
                    width: None,
                    height: None,
                },
            ])?,
        },
        Message::Ok {
            id: 81,
            result: serde_json::to_value(AttachedPart { data: "YWI=".into(), end: true })?,
        },
        Message::Events {
            session: SessionId("s_80".into()),
            events: vec![Event {
                seq: 1,
                at: 1001,
                body: Body::ItemStarted {
                    item: ItemId("i_80".into()),
                    run: RunId("r_80".into()),
                    agent: AgentId("a_80".into()),
                    kind: ItemKind::Prompt,
                    name: String::new(),
                    args: None,
                    args_cut: 0,
                    key: None,
                    with: vec![Attached {
                        attachment: "at_3".into(),
                        name: "x.bin".into(),
                        kind: AttachedKind::File,
                        bytes: 9,
                        width: None,
                        height: None,
                    }],
                },
            }],
        },
        Message::Ok {
            id: 90,
            result: serde_json::to_value(PullLook {
                on: "acme/app".into(),
                branch: "fix/cache".into(),
                pull: Some(Pull {
                    number: 12,
                    url: "https://github.com/acme/app/pull/12".into(),
                    title: "Forget what is old".into(),
                    state: PullState::Open,
                    draft: true,
                    base: "main".into(),
                    head: "abc".into(),
                    conflicts: true,
                    checks: vec![
                        PullCheck {
                            name: "CI / test".into(),
                            state: CheckState::Failed,
                            url: Some("https://github.com/acme/app/runs/1".into()),
                        },
                        PullCheck { name: "lint".into(), state: CheckState::Skipped, url: None },
                    ],
                    comments: vec![PullComment {
                        id: "5".into(),
                        author: "bob".into(),
                        at: "2026-12-22T03:00:00Z".into(),
                        path: Some("a.txt".into()),
                        line: Some(3),
                        body: "Too late.".into(),
                    }],
                    cut: true,
                }),
            })?,
        },
        Message::Ok {
            id: 91,
            result: serde_json::to_value(PullLook {
                on: "acme/app".into(),
                branch: "topic".into(),
                pull: None,
            })?,
        },
        Message::Ok {
            id: 92,
            result: serde_json::to_value(PullOpened {
                number: 13,
                url: "https://github.com/acme/app/pull/13".into(),
            })?,
        },
    ] {
        println!("{}", serde_json::to_string(&m)?);
    }
    Ok(())
}
